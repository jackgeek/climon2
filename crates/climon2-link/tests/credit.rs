//! Credit at the Link layer (#497): the Link-layer parts of LIM-10 of the
//! monitor-link acceptance criteria. A link peer stand-in grants credit to
//! a real relay, and sends events past the credit to a real hub monitor.

mod samples;
mod support;
mod wire;

use climon2_link::client::Error;
use climon2_link::{
    EndReason, HubStream, Input, Refused, RelayEnd, RelayRecord, RelayStream, RequestRefused,
    StreamEnded,
};
use samples::{LATER, LEAST_CREDIT, from_hub, from_relay, hub_streaming, on, relay_streaming};
use wire::{StandIn, hex, step};

/// The Credit page's example: 16,384 more bytes.
fn credit_record() -> Vec<u8> {
    hex("25 00 00 40 00")
}

/// Credit crosses in the Credit page's layout, both ways.
#[test]
fn lim_10_credit_has_the_published_layout() {
    let (mut hub, mut stand_in) = hub_streaming();
    hub.send(&from_hub(1, HubStream::Credit(16_384)))
        .expect("Credit");
    let output = step(&mut hub, LATER, Input::Tick);
    assert_eq!(stand_in.open(&output.bytes), [on(1, &credit_record())]);

    let (mut relay, mut stand_in) = relay_streaming();
    let unit = stand_in.unit(1, 0, &credit_record());
    step(&mut relay, LATER, Input::Bytes(&unit));
    assert_eq!(relay.records(), [from_hub(1, HubStream::Credit(16_384))]);
}

/// A Display event on stream 1 carrying `size` bytes. Its record is 29
/// bytes and the display: the tag, the generation, the period, the
/// restoration ID and the length of the bytes (the Event page's example
/// carries two bytes in 31).
fn display(size: usize) -> RelayRecord {
    from_relay(1, RelayStream::Event(samples::display(size, 0x68)))
}

/// LIM-10 (#503): what a hub monitor grants back for an Event it drained
/// is the Event's record length, tag included: 31 bytes for the Event
/// page's two-byte example.
#[test]
fn lim_10_an_events_credit_is_its_record_length() {
    let event = RelayStream::Event(samples::display(2, 0x68));
    assert_eq!(event.length(), 31);
    assert_eq!(RelayStream::Event(samples::display(0, 0x68)).length(), 29);
}

/// Grants stream 1 `amount` more bytes from the stand-in.
fn grant(relay: &mut RelayEnd, stand_in: &mut StandIn, amount: u32) {
    let record = [&[0x25][..], &amount.to_be_bytes()].concat();
    let unit = stand_in.unit(1, 0, &record);
    let output = step(relay, LATER, Input::Bytes(&unit));
    assert!(
        output.bytes.is_empty(),
        "nothing queued, and nothing in answer"
    );
}

/// A relay linked with the stand-in, which opened stream 1 with the least
/// first credit, answered with Stream opened, and then spent all of that
/// credit but `credit` bytes on one Display event.
fn relay_with_credit(credit: u32) -> (RelayEnd, StandIn) {
    let (mut relay, mut stand_in) = samples::linked_relay();
    let mut open = samples::open_stream_record();
    open.truncate(open.len() - 4);
    open.extend(LEAST_CREDIT.to_be_bytes());
    let unit = stand_in.unit(1, 0, &open);
    step(&mut relay, LATER, Input::Bytes(&unit));
    assert_eq!(relay.records().len(), 1, "Open stream");
    relay
        .send(&from_relay(1, samples::stream_opened()))
        .expect("Stream opened");
    let spent = (LEAST_CREDIT - credit) as usize;
    relay
        .send(&display(spent - 29))
        .expect("the spending event");
    let output = step(&mut relay, LATER, Input::Tick);
    assert!(stand_in.open(&output.bytes).len() >= 2, "opened and spent");
    (relay, stand_in)
}

fn no_error() -> Error {
    Error {
        origin: 0,
        code: String::new(),
        message: String::new(),
    }
}

/// The relay takes an Event only when the stream's credit covers all of
/// its record, tag included. It holds no Event past the credit: its caller
/// keeps the rest in the client library until a Credit arrives.
#[test]
fn lim_10_an_event_takes_its_records_length_in_credit() {
    let (mut relay, mut stand_in) = relay_with_credit(61);
    relay.send(&display(2)).expect("31 bytes of 61");
    assert_eq!(relay.send(&display(2)), Err(Refused::Credit), "31 of 30");
    relay.send(&display(1)).expect("30 bytes of 30");
    assert_eq!(relay.send(&display(0)), Err(Refused::Credit), "29 of none");
    let output = step(&mut relay, LATER, Input::Tick);
    assert_eq!(stand_in.open(&output.bytes).len(), 2, "two events");

    grant(&mut relay, &mut stand_in, 28);
    assert_eq!(relay.records(), [from_hub(1, HubStream::Credit(28))]);
    assert_eq!(relay.send(&display(0)), Err(Refused::Credit), "29 of 28");
    grant(&mut relay, &mut stand_in, 1);
    relay.send(&display(0)).expect("29 bytes of 29");
    let output = step(&mut relay, LATER, Input::Tick);
    assert_eq!(stand_in.open(&output.bytes).len(), 1, "a third event");
}

/// Credit counts Events and nothing else: a stream with none still sends
/// Request refused and Stream ended.
#[test]
fn lim_10_only_events_use_credit() {
    let (mut relay, _) = relay_with_credit(0);
    assert_eq!(relay.send(&display(0)), Err(Refused::Credit));
    let refused = RelayStream::RequestRefused(RequestRefused {
        request_id: 9,
        code: 5,
        error: no_error(),
    });
    relay
        .send(&from_relay(1, refused))
        .expect("Request refused");
    let ended = RelayStream::Ended(StreamEnded {
        reason: EndReason::ClientEnded,
        workers_cleanup: 1,
        generation: 3,
        client_outcome: 1,
        retry: 1,
        leave: 2,
        attachment_detached: 0,
        connection_closed: 1,
        error: no_error(),
    });
    relay.send(&from_relay(1, ended)).expect("Stream ended");
}

/// The hub monitor grants no Credit of nothing, none that would take the
/// stream past 4,294,967,295 bytes, and none before the relay answers or
/// after its own Close stream. Each Event it receives frees its length to
/// grant again.
#[test]
fn lim_10_the_hub_monitor_grants_only_credit_a_stream_can_hold() {
    let (mut hub, _) = samples::linked_hub();
    hub.send(&from_hub(1, samples::open_stream()))
        .expect("Open");
    let early = hub.send(&from_hub(1, HubStream::Credit(1)));
    assert_eq!(early, Err(Refused::OutOfTurn), "before the answer");

    let (mut hub, mut stand_in) = hub_streaming();
    let grant = |amount| from_hub(1, HubStream::Credit(amount));
    let room = 4_294_967_295 - 1_048_576;
    assert_eq!(hub.send(&grant(0)), Err(Refused::Credit), "nothing");
    assert_eq!(hub.send(&grant(room + 1)), Err(Refused::Credit));
    hub.send(&grant(room))
        .expect("up to the most a stream holds");
    assert_eq!(hub.send(&grant(1)), Err(Refused::Credit), "one past it");

    let (_, event) = samples::events().remove(0);
    let unit = stand_in.unit(1, 0, &event);
    step(&mut hub, LATER, Input::Bytes(&unit));
    assert_eq!(hub.records().len(), 1, "the event");
    let length = event.len() as u32;
    assert_eq!(hub.send(&grant(length + 1)), Err(Refused::Credit));
    hub.send(&grant(length)).expect("the event's length");

    hub.send(&from_hub(1, HubStream::Close))
        .expect("Close stream");
    let late = hub.send(&grant(1));
    assert_eq!(late, Err(Refused::OutOfTurn), "after Close stream");
}

/// LIM-14 (Link): an Open stream gives at least 16,384 bytes of first
/// credit, room for the largest annotations record with its framing. The
/// hub monitor sends none that gives less, and a relay that receives one
/// closes the link with "protocol violation"; 16,384 is taken.
#[test]
fn lim_14_an_open_stream_gives_at_least_16384_bytes_of_credit() {
    let open = |credit| {
        let mut open = samples::open_stream_record();
        open.truncate(open.len() - 4);
        open.extend(u32::to_be_bytes(credit));
        open
    };
    let (mut relay, mut stand_in) = samples::linked_relay();
    let unit = stand_in.unit(1, 0, &open(16_383));
    let output = step(&mut relay, LATER, Input::Bytes(&unit));
    assert_eq!(stand_in.open(&output.bytes), [VIOLATION]);
    assert!(output.close);
    assert!(relay.records().is_empty());

    let (mut relay, mut stand_in) = samples::linked_relay();
    let unit = stand_in.unit(1, 0, &open(16_384));
    let output = step(&mut relay, LATER, Input::Bytes(&unit));
    assert!(output.bytes.is_empty() && !output.close);
    assert_eq!(relay.records().len(), 1, "Open stream");

    let (mut hub, _) = samples::linked_hub();
    let short = climon2_link::OpenStream {
        session: samples::SESSION_ID,
        generation: 3,
        credit: 16_383,
    };
    let sent = hub.send(&from_hub(1, HubStream::Open(short)));
    assert_eq!(sent, Err(Refused::OutOfTurn));
}

/// The plaintext of a Close unit that gives "protocol violation".
const VIOLATION: [u8; 8] = [0, 0, 0, 0, 0, 0x02, 0x00, 0x08];

/// Advertisement never waits behind session output: with stream 1 out of
/// credit and an Event refused, an advertisement goes out at once.
#[test]
fn lim_10_advertisement_does_not_wait_for_credit() {
    let (mut relay, mut stand_in) = relay_with_credit(0);
    assert_eq!(relay.send(&display(0)), Err(Refused::Credit));
    let snapshot = samples::advertise(climon2_link::Advertisement::SnapshotComplete);
    relay.send(&snapshot).expect("Snapshot complete");
    let output = step(&mut relay, LATER, Input::Tick);
    assert_eq!(stand_in.open(&output.bytes), [on(0, &[0x12])]);
}
