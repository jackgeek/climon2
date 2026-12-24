//! Hello, Close and the framing of records into units at the Link layer
//! (#494), as the Hello and Close pages and the shared rules publish them.
//! A link peer stand-in sends the bytes, one deliberate defect at a time.

mod samples;
mod support;
mod wire;

use climon2_link::{
    Advertisement, Ended, Hello, HubClose, HubEnd, Input, Link, MonitorInstance, Output, Refused,
    RelayClose, RelayEnd, RelayStream, Time,
};
use std::collections::BTreeSet;
use std::time::Duration;
use wire::{SECOND, StandIn, hub_end, hub_key, relay_end, relay_key, step};

/// The Hello the relay stand-in of these tests sends: `2.5.1`, `forge`,
/// 16,384 and, as every relay, a monitor instance of 16 zero bytes.
const RELAY_HELLO: &[u8] =
    b"\x01\0\0\0\x052.5.1\0\0\0\x05forge\0\0\0\0\0\0\x40\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";

/// A relay that remembers the stand-in, dialled by it and linked.
fn linked_relay() -> (RelayEnd, StandIn) {
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    let mut stand_in = StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
    let hello = stand_in.record(&wire::HELLO);
    let output = step(&mut relay, SECOND, Input::Bytes(&hello));
    assert_eq!(stand_in.open(&output.bytes), [on_control(RELAY_HELLO)]);
    assert_eq!(
        output.deadline,
        Some(Time::since_start(6 * SECOND)),
        "only the keepalive's deadline once linked"
    );
    assert!(matches!(relay.link(), Link::Established(_)));
    (relay, stand_in)
}

/// A hub monitor answered by the stand-in and linked.
fn linked_hub() -> (HubEnd, StandIn) {
    let mut hub = hub_end(hub_key(), relay_key().public());
    let mut stand_in = StandIn::answer(&mut hub, [0x22; 32]);
    let hello = stand_in.record(RELAY_HELLO);
    let output = step(&mut hub, SECOND, Input::Bytes(&hello));
    assert_eq!(
        output,
        Output {
            deadline: Some(Time::since_start(5 * SECOND)),
            ..Output::default()
        },
        "nothing to send, and only the keepalive's deadline once linked"
    );
    assert!(matches!(hub.link(), Link::Established(_)));
    (hub, stand_in)
}

/// The plaintext of a one-unit record on stream 0.
fn on_control(record: &[u8]) -> Vec<u8> {
    [&[0, 0, 0, 0, 0][..], record].concat()
}

/// The plaintext of a Close unit with this code.
fn close_unit(code: u16) -> Vec<u8> {
    on_control(&[&[0x02][..], &code.to_be_bytes()].concat())
}

/// What a relay that the stand-in linked with does with `bytes`: the
/// plaintexts it sends back and whether it closes.
fn relay_given(bytes: impl FnOnce(&mut StandIn) -> Vec<u8>) -> (RelayEnd, Vec<Vec<u8>>, bool) {
    let (mut relay, mut stand_in) = linked_relay();
    let bytes = bytes(&mut stand_in);
    let output = step(&mut relay, 2 * SECOND, Input::Bytes(&bytes));
    let sent = stand_in.open(&output.bytes);
    (relay, sent, output.close)
}

/// The same for a hub monitor.
fn hub_given(bytes: impl FnOnce(&mut StandIn) -> Vec<u8>) -> (HubEnd, Vec<Vec<u8>>, bool) {
    let (mut hub, mut stand_in) = linked_hub();
    let bytes = bytes(&mut stand_in);
    let output = step(&mut hub, 2 * SECOND, Input::Bytes(&bytes));
    let sent = stand_in.open(&output.bytes);
    (hub, sent, output.close)
}

/// Asserts that a relay given `bytes` on an established link sends Close
/// with "protocol violation" and closes.
fn relay_refuses(what: &str, bytes: impl FnOnce(&mut StandIn) -> Vec<u8>) {
    let (mut relay, sent, closed) = relay_given(bytes);
    assert_eq!(sent, [close_unit(8)], "{what}");
    assert!(closed, "{what}");
    let left = Link::Ended(Ended::Left(RelayClose::ProtocolViolation));
    assert_eq!(relay.link(), &left, "{what}");
    assert!(relay.records().is_empty(), "{what}");
}

/// Each reason the Close page gives, sent by the end that may send it, has
/// its code on the wire, ends the link for both ends and closes the byte
/// stream once the record is written.
#[test]
fn close_ends_the_link_with_its_reason_code() {
    let relay_reasons = [
        (RelayClose::Cut, 1),
        (RelayClose::Stopping, 2),
        (RelayClose::Restarting, 3),
        (RelayClose::NotPaired, 4),
        (RelayClose::OnHold, 5),
        (RelayClose::Busy, 6),
        (RelayClose::Replaced, 7),
        (RelayClose::ProtocolViolation, 8),
        (RelayClose::Superseded, 9),
        (RelayClose::Full, 10),
    ];
    for (reason, code) in relay_reasons {
        let (mut relay, mut stand_in) = linked_relay();
        relay.close(reason).expect("closed");
        let output = step(&mut relay, 2 * SECOND, Input::Tick);
        assert_eq!(
            stand_in.open(&output.bytes),
            [close_unit(code)],
            "{reason:?}"
        );
        assert!(output.close, "{reason:?}");
        assert_eq!(relay.link(), &Link::Ended(Ended::Left(reason)));

        let (hub, _, closed) = hub_given(|stand_in| stand_in.record(&[2, 0, code as u8]));
        assert_eq!(
            hub.link(),
            &Link::Ended(Ended::Closed(reason)),
            "{reason:?}"
        );
        assert!(closed, "{reason:?}");
    }
    let hub_reasons = [
        (HubClose::ProtocolViolation, 8),
        (HubClose::Disconnected, 32),
        (HubClose::Forgotten, 33),
        (HubClose::Stopped, 34),
    ];
    for (reason, code) in hub_reasons {
        let (mut hub, mut stand_in) = linked_hub();
        hub.close(reason).expect("closed");
        let output = step(&mut hub, 2 * SECOND, Input::Tick);
        assert_eq!(
            stand_in.open(&output.bytes),
            [close_unit(code)],
            "{reason:?}"
        );
        assert!(output.close, "{reason:?}");
        assert_eq!(hub.link(), &Link::Ended(Ended::Left(reason)));

        let (relay, _, closed) = relay_given(|stand_in| stand_in.record(&[2, 0, code as u8]));
        assert_eq!(
            relay.link(),
            &Link::Ended(Ended::Closed(reason)),
            "{reason:?}"
        );
        assert!(closed, "{reason:?}");
    }
}

/// The Close page's example: a relay on hold refuses a link with `02 00
/// 05`, the record whole.
#[test]
fn close_has_the_published_layout() {
    let (hub, _, _) = hub_given(|stand_in| stand_in.record(&[0x02, 0x00, 0x05]));
    assert_eq!(hub.link(), &Link::Ended(Ended::Closed(RelayClose::OnHold)));
}

/// A reason the receiver does not know, or one only the receiver's own
/// side may send, is handled as "protocol violation".
#[test]
fn an_unknown_or_misdirected_close_reason_is_a_protocol_violation() {
    for code in [0_u16, 11, 31, 32, 33, 34, 35, 0x0104, u16::MAX] {
        let (hub, _, closed) =
            hub_given(|stand_in| stand_in.record(&[&[2][..], &code.to_be_bytes()].concat()));
        let violation = Link::Ended(Ended::Closed(RelayClose::ProtocolViolation));
        assert_eq!(hub.link(), &violation, "code {code}");
        assert!(closed);
    }
    for code in [0_u16, 1, 4, 7, 9, 10, 31, 35, 0x0108, u16::MAX] {
        let (relay, _, _) =
            relay_given(|stand_in| stand_in.record(&[&[2][..], &code.to_be_bytes()].concat()));
        let violation = Link::Ended(Ended::Closed(HubClose::ProtocolViolation));
        assert_eq!(relay.link(), &violation, "code {code}");
    }
}

/// A Close whose body is not one `u16` is malformed: a protocol violation.
#[test]
fn a_malformed_close_is_a_protocol_violation() {
    relay_refuses("no reason", |stand_in| stand_in.record(&[0x02]));
    relay_refuses("one byte", |stand_in| stand_in.record(&[0x02, 0x00]));
    relay_refuses("three bytes", |stand_in| {
        stand_in.record(&[0x02, 0x00, 0x20, 0x00])
    });
}

/// A Hello that breaks its layout or a limit, a second Hello, and any
/// record before Hello are protocol violations. So is the first unit of a
/// session stream's record before Hello, though the record is not whole.
#[test]
fn a_bad_hello_or_a_record_out_of_turn_is_a_protocol_violation() {
    relay_refuses("a second Hello", |stand_in| stand_in.record(&wire::HELLO));

    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    let mut stand_in = StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
    let early = stand_in.record(&[0x41, 0x00]);
    let output = step(&mut relay, SECOND, Input::Bytes(&early));
    assert_eq!(
        stand_in.open(&output.bytes),
        [close_unit(8)],
        "a record before Hello"
    );
    assert!(output.close);

    for (what, stream, flags, record) in [
        ("a Close before Hello", 0, 0, &[0x02, 0x00, 0x20][..]),
        ("a session stream before Hello", 1, 0, &wire::HELLO[..]),
        ("a session stream's unit before Hello", 1, 1, &[0x41][..]),
    ] {
        let mut relay = relay_end(relay_key(), &[hub_key().public()]);
        let mut stand_in = StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
        let early = stand_in.unit(stream, flags, record);
        let output = step(&mut relay, SECOND, Input::Bytes(&early));
        assert_eq!(stand_in.open(&output.bytes), [close_unit(8)], "{what}");
    }

    // Session with half a layout, and Snapshot complete, which is whole:
    // only the link not being established yet refuses that one (#1312).
    for early in [&[0x10, 0x00][..], &[0x12]] {
        let mut hub = hub_end(hub_key(), relay_key().public());
        let mut stand_in = StandIn::answer(&mut hub, [0x22; 32]);
        let record = stand_in.record(early);
        let output = step(&mut hub, SECOND, Input::Bytes(&record));
        assert_eq!(
            stand_in.open(&output.bytes),
            [close_unit(8)],
            "{early:?} before the relay's Hello"
        );
        assert_eq!(
            hub.link(),
            &Link::Ended(Ended::Left(HubClose::ProtocolViolation))
        );
    }
}

/// A relay that refuses sends Close in place of its Hello: the hub monitor
/// learns the reason and nothing else, and closes without a reply.
#[test]
fn a_close_in_place_of_the_relays_hello_ends_the_link_with_its_reason() {
    let mut hub = hub_end(hub_key(), relay_key().public());
    let mut stand_in = StandIn::answer(&mut hub, [0x22; 32]);
    let close = stand_in.record(&[0x02, 0x00, 0x04]);
    let output = step(&mut hub, SECOND, Input::Bytes(&close));

    assert!(output.close && output.bytes.is_empty());
    let not_paired = Link::Ended(Ended::Closed(RelayClose::NotPaired));
    assert_eq!(hub.link(), &not_paired);
}

/// A Hello record as the Hello page lays it out, from the monitor instance
/// of the page's example.
fn hello_body(release: &[u8], name: &[u8], tokens: &[&[u8]], largest: u32) -> Vec<u8> {
    let text = |bytes: &[u8]| [&(bytes.len() as u32).to_be_bytes()[..], bytes].concat();
    let mut body = vec![0x01];
    body.extend(text(release));
    body.extend(text(name));
    body.extend((tokens.len() as u32).to_be_bytes());
    for token in tokens {
        body.extend(text(token));
    }
    body.extend(largest.to_be_bytes());
    body.extend(wire::INSTANCE);
    body
}

/// What a relay that the stand-in dialled does with this Hello: whether it
/// answers with its own.
fn relay_accepts_hello(hello: &[u8]) -> bool {
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    let mut stand_in = StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
    let bytes = stand_in.record(hello);
    let output = step(&mut relay, SECOND, Input::Bytes(&bytes));
    let sent = stand_in.open(&output.bytes);
    match sent[..] {
        [ref only] if only == &on_control(RELAY_HELLO) => true,
        [ref only] if only == &close_unit(8) => false,
        _ => panic!("neither Hello nor Close: {sent:02x?}"),
    }
}

/// The Hello page's limits: a release of 1 to 64 bytes, a name of at most
/// 64, at most 64 capability tokens of at most 64 bytes, valid UTF-8 and a
/// largest record of at least 16,384. Tokens are read and ignored.
///
/// LIM-07 (Contract): Hello's one stated number is the largest record.
#[test]
fn a_hello_is_held_to_the_published_limits() {
    let byte_64: &[u8] = &[b'r'; 64];
    let accepted = [
        hello_body(b"2", b"", &[], 16_384),
        hello_body(byte_64, byte_64, &[byte_64], u32::MAX),
        hello_body(b"2", b"", &[&b"t"[..]; 64], 16_384),
        hello_body(
            "é".as_bytes(),
            "ü".as_bytes(),
            &[&b"x"[..], &b""[..]],
            16_384,
        ),
    ];
    for hello in accepted {
        assert!(relay_accepts_hello(&hello), "{hello:02x?}");
    }
    let refused = [
        ("no release", hello_body(b"", b"atlas", &[], 16_384)),
        ("a long release", hello_body(&[b'r'; 65], b"", &[], 16_384)),
        ("a long name", hello_body(b"2", &[b'n'; 65], &[], 16_384)),
        ("65 tokens", hello_body(b"2", b"", &[&b"t"[..]; 65], 16_384)),
        (
            "a long token",
            hello_body(b"2", b"", &[&[b't'; 65][..]], 16_384),
        ),
        ("a small ceiling", hello_body(b"2", b"", &[], 16_383)),
        ("a release not UTF-8", hello_body(b"\xff", b"", &[], 16_384)),
        ("a name not UTF-8", hello_body(b"2", b"\xc3", &[], 16_384)),
        (
            "a token not UTF-8",
            hello_body(b"2", b"", &[&b"\x80"[..]], 16_384),
        ),
    ];
    for (what, hello) in refused {
        assert!(!relay_accepts_hello(&hello), "{what}");
    }
    let whole = hello_body(b"2", b"atlas", &[&b"t"[..]], 16_384);
    for cut in 1..whole.len() {
        assert!(!relay_accepts_hello(&whole[..cut]), "cut to {cut} bytes");
    }
    assert!(!relay_accepts_hello(&[&whole[..], &[0]].concat()), "long");
    let mut lying = whole.clone();
    lying[4] = 2;
    assert!(!relay_accepts_hello(&lying), "a length past its text");
}

/// HOME-03 (Link; R1, R4): a Hello ends with 16 bytes of monitor instance
/// behind no length. The hub monitor's is the Hello page's example, byte
/// for byte, and the relay reads the instance it states; any 16 bytes are
/// one.
#[test]
fn home_03_a_hello_ends_with_its_monitor_instance() {
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    let mut hub = hub_end(hub_key(), relay_key().public());
    let stand_in = StandIn::answer(&mut hub, [0x22; 32]);
    drop(stand_in);

    let example = wire::hex(
        "01 00 00 00 05 32 2e 34 2e 30 00 00 00 05 61 74
         6c 61 73 00 00 00 00 00 10 00 00 8f 3a 51 0c e7
         44 9b 20 d6 18 a3 7f 05 be c2 d1",
    );
    assert_eq!(wire::HELLO[..], example, "the page's example");
    assert_eq!(example[27..], wire::INSTANCE, "its last 16 bytes");

    let mut stand_in = StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
    let hello = stand_in.record(&example);
    step(&mut relay, SECOND, Input::Bytes(&hello));
    let Link::Established(peer) = relay.link() else {
        panic!("linked");
    };
    let stated = MonitorInstance::from_bytes(wire::INSTANCE);
    assert_eq!(peer.hello.monitor_instance(), stated);
    assert_eq!(stated.short(), "8f3a510c", "as a log names it");
    let full: String = wire::INSTANCE
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(stated.hex(), full, "as a status file is named (#712)");
    assert!(full.starts_with("8f3a510c") && full.len() == 32);

    for instance in [[0x00; 16], [0xff; 16]] {
        let body = hello_body(b"2", b"", &[], 16_384);
        let hello = [&body[..body.len() - 16], &instance].concat();
        assert!(relay_accepts_hello(&hello), "{instance:02x?}");
    }
}

/// HOME-03 (Link; R3): the relay's Hello states 16 zero bytes, which the
/// hub monitor neither checks nor uses: it links whatever they are.
#[test]
fn home_03_the_relay_states_zeros_which_the_hub_monitor_ignores() {
    let (_, _) = linked_relay();
    assert_eq!(RELAY_HELLO[RELAY_HELLO.len() - 16..], [0; 16]);
    assert_eq!(
        wire::relay_hello().monitor_instance(),
        MonitorInstance::RELAY
    );

    for instance in [[0x00; 16], [0x5a; 16]] {
        let mut hub = hub_end(hub_key(), relay_key().public());
        let mut stand_in = StandIn::answer(&mut hub, [0x22; 32]);
        let hello = [&RELAY_HELLO[..RELAY_HELLO.len() - 16], &instance].concat();
        let bytes = stand_in.record(&hello);
        let output = step(&mut hub, SECOND, Input::Bytes(&bytes));
        assert!(output.bytes.is_empty() && !output.close, "{instance:02x?}");
        assert!(matches!(hub.link(), Link::Established(_)));
    }
}

/// HOME-03 (Link; R9): a Hello without the Monitor instance field, as a
/// build from before the field sends, is a protocol violation at either
/// end. So is one whose field is short or long.
#[test]
fn home_03_a_hello_without_its_monitor_instance_is_a_protocol_violation() {
    let whole = hello_body(b"2.4.0", b"atlas", &[], 1_048_576);
    let older = &whole[..whole.len() - 16];
    assert!(relay_accepts_hello(&whole));
    assert!(!relay_accepts_hello(older), "no field");
    assert!(!relay_accepts_hello(&whole[..whole.len() - 1]), "15 bytes");
    assert!(!relay_accepts_hello(&[&whole[..], &[0]].concat()), "17");

    let mut hub = hub_end(hub_key(), relay_key().public());
    let mut stand_in = StandIn::answer(&mut hub, [0x22; 32]);
    let bytes = stand_in.record(&RELAY_HELLO[..RELAY_HELLO.len() - 16]);
    let output = step(&mut hub, SECOND, Input::Bytes(&bytes));
    assert_eq!(stand_in.open(&output.bytes), [close_unit(8)]);
    assert_eq!(
        hub.link(),
        &Link::Ended(Ended::Left(HubClose::ProtocolViolation))
    );
}

/// A Hello record is at most 4,096 bytes, whatever the receiver's ceiling.
#[test]
fn a_hello_longer_than_4096_bytes_is_a_protocol_violation() {
    let tokens = [&[b't'; 64][..]; 64];
    let long = hello_body(b"2", b"", &tokens, 16_384);
    assert!(long.len() > 4_096);
    let mut hub = hub_end(hub_key(), relay_key().public());
    let mut stand_in = StandIn::answer(&mut hub, [0x22; 32]);
    let bytes = stand_in.fragmented(0, &long);
    let output = step(&mut hub, SECOND, Input::Bytes(&bytes));
    assert_eq!(stand_in.open(&output.bytes), [close_unit(8)]);
}

/// `Hello::new` makes only a Hello within the limits, and it reads back
/// what it was given.
#[test]
fn a_hello_is_made_only_within_the_limits() {
    let made = Hello::new("2.4.0", "atlas", 16_384).expect("a valid Hello");
    assert_eq!(
        (made.release(), made.name(), made.largest_record()),
        ("2.4.0", "atlas", 16_384)
    );
    let long = "x".repeat(64);
    assert!(Hello::new(&long, &long, 16_384).is_some());
    assert!(Hello::new("", "atlas", 16_384).is_none());
    assert!(Hello::new(&"x".repeat(65), "", 16_384).is_none());
    assert!(Hello::new("2", &"x".repeat(65), 16_384).is_none());
    assert!(Hello::new("2", "", 16_383).is_none());
}

/// The units of one record arrive in order and form it; units of other
/// streams may come between them, and a keepalive may come between the
/// units of a session stream's record.
#[test]
fn fragments_form_records_with_other_streams_between_them() {
    let (mut hub, mut stand_in) = samples::hub_streaming();
    let (event, record) = samples::events().remove(1);
    let session = samples::session_record();
    let bytes = [
        stand_in.unit(1, 1, &record[..10]),
        stand_in.unit(0, 1, &session[..20]),
        stand_in.unit(0, 0, &session[20..]),
        stand_in.unit(1, 1, &record[10..30]),
        stand_in.unit(0, 0, b""),
        stand_in.unit(1, 0, &record[30..]),
    ]
    .concat();
    let output = step(&mut hub, 2 * SECOND, Input::Bytes(&bytes));

    assert!(output.bytes.is_empty() && !output.close);
    let session = Advertisement::Session(samples::session());
    assert_eq!(
        hub.records(),
        [
            samples::advertise(session),
            samples::from_relay(1, RelayStream::Event(event)),
        ]
    );
}

/// The framing rules of the shared page, each broken once: a protocol
/// violation that ends the link with Close.
#[test]
fn a_unit_that_breaks_the_framing_is_a_protocol_violation() {
    relay_refuses("a length under 21", |_| {
        [&[0x00, 0x14][..], &[0; 20]].concat()
    });
    relay_refuses("a length over 16,384", |_| vec![0x40, 0x01]);
    relay_refuses("a flag other than bit 0", |stand_in| {
        stand_in.unit(0, 0x02, b"\x41")
    });
    relay_refuses("a flag other than bit 0 beside it", |stand_in| {
        stand_in.unit(0, 0x03, b"\x41")
    });
    relay_refuses("an empty fragment that is no keepalive", |stand_in| {
        stand_in.unit(1, 0, b"")
    });
    relay_refuses("an empty fragment flagged more", |stand_in| {
        stand_in.unit(0, 1, b"")
    });
    relay_refuses("a keepalive inside a stream-0 record", |stand_in| {
        [stand_in.unit(0, 1, b"\x10"), stand_in.unit(0, 0, b"")].concat()
    });
    relay_refuses("a record over the receiver's ceiling", |stand_in| {
        stand_in.fragmented(1, &[0x41; 16_385])
    });
}

/// The control: the framing at its limits is accepted. A record exactly
/// at the receiver's ceiling, a unit of exactly 16,384 bytes of ciphertext
/// and a keepalive all pass without a reply.
#[test]
fn a_unit_at_the_limits_is_accepted() {
    let (mut relay, mut stand_in) = samples::relay_streaming();
    let input = |size| {
        let display = "00 00 00 00 00 00 00 03 00 00 00 00 00 00 00 02 00 00 00 00 00 00 00 01";
        let head = wire::hex(&format!("42 00 00 00 00 00 00 00 09 {display}"));
        [&head[..], &(size as u32).to_be_bytes(), &vec![b'x'; size]].concat()
    };
    let at_ceiling = input(16_384 - 37);
    assert_eq!(at_ceiling.len(), 16_384);
    let bytes = [
        stand_in.unit(1, 1, &at_ceiling[..8_000]),
        stand_in.unit(1, 1, &at_ceiling[8_000..16_000]),
        stand_in.unit(1, 0, &at_ceiling[16_000..]),
        stand_in.unit(0, 0, b""),
    ]
    .concat();
    let output = step(&mut relay, 2 * SECOND, Input::Bytes(&bytes));
    assert!(output.bytes.is_empty() && !output.close);
    assert_eq!(relay.records().len(), 1);

    let (mut hub, mut stand_in) = samples::hub_streaming();
    let event = samples::display(16_363 - 29, 0x61);
    let record =
        [
            &wire::hex(
                "8a 00 00 00 00 00 00 00 03 00 00 00 00 00 00 00 02 00 00 00 00 00 00 00 01",
            )[..],
            &(16_334_u32).to_be_bytes(),
            &[0x61; 16_334],
        ]
        .concat();
    let unit = stand_in.unit(1, 0, &record);
    assert_eq!(unit.len(), 2 + 16_384);
    let output = step(&mut hub, 2 * SECOND, Input::Bytes(&unit));
    assert!(output.bytes.is_empty() && !output.close);
    assert_eq!(
        hub.records(),
        [samples::from_relay(1, RelayStream::Event(event))]
    );
}

/// An end refuses to send anything before the link is established or
/// after it ends.
#[test]
fn an_end_refuses_to_send_unless_linked() {
    let open = samples::from_hub(1, samples::open_stream());
    let mut hub = hub_end(hub_key(), relay_key().public());
    assert_eq!(hub.send(&open), Err(Refused::NotLinked));
    assert_eq!(hub.close(HubClose::Stopped), Err(Refused::NotLinked));
    assert!(hub.records().is_empty());
    let snapshot = samples::advertise(Advertisement::SnapshotComplete);
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    assert_eq!(relay.send(&snapshot), Err(Refused::NotLinked));
    assert_eq!(relay.close(RelayClose::Stopping), Err(Refused::NotLinked));
    assert!(relay.records().is_empty());

    let (mut hub, _) = linked_hub();
    assert_eq!(hub.send(&open), Ok(()));
    hub.close(HubClose::Stopped).expect("closed");
    assert_eq!(hub.send(&open), Err(Refused::NotLinked));
    assert_eq!(hub.close(HubClose::Stopped), Err(Refused::NotLinked));
}

/// A byte stream that closes before the link is established fails it, and
/// one that closes an established link without Close loses it.
#[test]
fn a_closed_byte_stream_fails_or_loses_the_link() {
    let (mut relay, _) = linked_relay();
    let output = step(&mut relay, 2 * SECOND, Input::Closed);
    assert!(output.close && output.bytes.is_empty());
    assert_eq!(relay.link(), &Link::Ended(Ended::Lost));

    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
    let output = step(&mut relay, SECOND, Input::Closed);
    assert!(output.close && output.bytes.is_empty());
    assert_eq!(relay.link(), &Link::Ended(Ended::Failed));
}

/// An end whose connection has failed does nothing more, whatever it is
/// handed.
#[test]
fn a_failed_end_does_nothing_more() {
    let mut hub = hub_end(hub_key(), relay_key().public());
    step(&mut hub, Duration::ZERO, Input::Tick);
    step(&mut hub, Duration::ZERO, Input::Bytes(&wire::REPLY));
    step(&mut hub, SECOND, Input::Closed);
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    step(&mut relay, Duration::ZERO, Input::Bytes(&wire::REQUEST));
    step(&mut relay, SECOND, Input::Closed);

    for input in [Input::Tick, Input::Bytes(b"more"), Input::Closed] {
        assert_eq!(step(&mut hub, 2 * SECOND, input), Output::default());
        assert_eq!(step(&mut relay, 2 * SECOND, input), Output::default());
    }
    assert_eq!(hub.link(), &Link::Ended(Ended::Failed));
    assert_eq!(relay.link(), &Link::Ended(Ended::Failed));
}

/// REV-04: capability tokens travel only in Hello. Each end learns the
/// tokens the other lists, and ignores those it does not list itself: a
/// Hello that lists only tokens this end does not know establishes a link
/// with no capability in use.
#[test]
fn rev_04_unknown_capability_tokens_are_ignored() {
    let tokens: [&[u8]; 3] = [b"credit-v9", b"x", b"x"];
    let learnt: BTreeSet<String> = ["credit-v9".to_owned(), "x".to_owned()].into();
    let hub_hello = hello_body(b"2.4.0", b"atlas", &tokens, 1_048_576);
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    let mut stand_in = StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
    let bytes = stand_in.record(&hub_hello);
    let output = step(&mut relay, SECOND, Input::Bytes(&bytes));
    assert_eq!(stand_in.open(&output.bytes), [on_control(RELAY_HELLO)]);
    let Link::Established(peer) = relay.link() else {
        panic!("linked");
    };
    assert_eq!(peer.hello.capabilities(), &learnt, "each token once");
    assert!(peer.shared.is_empty());

    let mut hub = hub_end(hub_key(), relay_key().public());
    let mut stand_in = StandIn::answer(&mut hub, [0x22; 32]);
    let relay_hello = hello_body(b"2.5.1", b"forge", &tokens, 16_384);
    let bytes = stand_in.record(&relay_hello);
    let output = step(&mut hub, SECOND, Input::Bytes(&bytes));
    assert!(output.bytes.is_empty() && !output.close);
    let Link::Established(peer) = hub.link() else {
        panic!("linked");
    };
    assert_eq!(peer.hello.capabilities(), &learnt);
    assert!(peer.shared.is_empty());
    assert_eq!(stand_in.first.bytes.len(), 2 + 5 + 43 + 16, "no token sent");
}

/// `count` distinct capability tokens of at least `length` bytes.
fn tokens(count: usize, length: usize) -> Vec<String> {
    (0..count).map(|n| format!("{n:0>length$}")).collect()
}

/// An end lists its capability tokens within the Hello page's limits: at
/// most 64 tokens of at most 64 bytes, in a Hello record of at most 4,096
/// bytes. A token listed twice is listed once.
#[test]
fn a_hello_lists_capabilities_within_the_published_limits() {
    let hello = || Hello::new("2", "", 16_384).unwrap();
    let list = |tokens: &[String]| hello().listing(tokens.iter().map(String::as_str));
    for fits in [tokens(64, 1), tokens(1, 64), Vec::new()] {
        let listed = list(&fits).expect("within the limits");
        assert_eq!(listed.capabilities(), &fits.iter().cloned().collect());
    }
    assert_eq!(list(&tokens(65, 2)), None, "65 tokens");
    assert_eq!(list(&tokens(1, 65)), None, "a long token");
    let twice = hello().listing(["a", "a", "b"]).unwrap();
    assert_eq!(twice.capabilities().len(), 2);

    // The record is the tag, 34 bytes of fixed fields and lengths, then 4
    // bytes and the token for each token: 59 of 64 bytes and one of 46
    // make 4,096 bytes.
    let mut most = tokens(59, 64);
    most.push("y".repeat(46));
    assert!(list(&most).is_some(), "a record of 4,096 bytes");
    most.pop();
    most.push("y".repeat(47));
    assert_eq!(list(&most), None, "a record of 4,097 bytes");
}

/// An end sends the tokens it lists in its Hello, each once and in order,
/// and the end that receives them learns them.
#[test]
fn a_hello_sends_the_tokens_it_lists() {
    let relay_hello = wire::relay_hello()
        .listing(["zeta-v1", "alpha-v1"])
        .unwrap();
    let mut relay = RelayEnd::new(wire::revision_1(), support::pairing::uninvited()).linking(
        relay_key(),
        vec![hub_key().public()],
        relay_hello.clone(),
    );
    let mut stand_in = StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
    let bytes = stand_in.record(&wire::HELLO);
    let output = step(&mut relay, SECOND, Input::Bytes(&bytes));
    let listed = hello_body(b"2.5.1", b"forge", &[b"alpha-v1", b"zeta-v1"], 16_384);
    let zeroed = [&listed[..listed.len() - 16], &[0; 16]].concat();
    assert_eq!(stand_in.open(&output.bytes), [on_control(&zeroed)]);
    assert!(matches!(relay.link(), Link::Established(peer) if peer.shared.is_empty()));
}

/// Each reason reads as the Close page names it, for the screens and logs
/// of either end.
#[test]
fn each_close_reason_reads_as_the_close_page_names_it() {
    let relay_reasons = [
        (RelayClose::Cut, "cut by the relay's user"),
        (RelayClose::Stopping, "relay stopping"),
        (RelayClose::Restarting, "relay restarting for an upgrade"),
        (RelayClose::NotPaired, "not paired"),
        (RelayClose::OnHold, "on hold"),
        (RelayClose::Busy, "busy with another hub monitor"),
        (
            RelayClose::Replaced,
            "replaced by a newly paired hub monitor",
        ),
        (RelayClose::ProtocolViolation, "protocol violation"),
        (
            RelayClose::Superseded,
            "superseded by its own new connection",
        ),
        (RelayClose::Full, "relay full"),
    ];
    for (reason, text) in relay_reasons {
        assert_eq!(reason.to_string(), text);
    }
    let hub_reasons = [
        (HubClose::ProtocolViolation, "protocol violation"),
        (
            HubClose::Disconnected,
            "hub monitor disconnected by its user",
        ),
        (HubClose::Forgotten, "forgotten by the hub monitor"),
        (HubClose::Stopped, "hub monitor stopped"),
    ];
    for (reason, text) in hub_reasons {
        assert_eq!(reason.to_string(), text);
    }
}
