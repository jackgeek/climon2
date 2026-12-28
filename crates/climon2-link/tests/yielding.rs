//! Yield and Retake at the Link layer (#1312; ADR 0019): the two requests,
//! their three answers and the beginning of a last screen cross only under
//! the link capability `yield-v1`. With it in use each has the layout its
//! page publishes; without it an end sends none of them, and one that
//! arrives is a protocol violation, as a record with an unknown tag is.
//! A link peer stand-in at the other end sees and sends the bytes.

mod samples;
mod support;
mod wire;

use climon2_link::client::{
    Answer, Arguments, AuthorityResult, Data, Error, Event, Geometry, Request, Response,
    Restoration, Retake, YIELD,
};
use climon2_link::{
    Ended, HubClose, HubEnd, HubStream, Input, Link, Refused, RelayClose, RelayEnd, RelayStream,
};
use samples::{
    LATER, from_hub, from_relay, on, open_stream, open_stream_record, stream_opened,
    stream_opened_record,
};
use wire::{SECOND, StandIn, hex, hub_key, relay_key, step};

/// The plaintext of a Close unit that gives "protocol violation".
const VIOLATION: [u8; 8] = [0, 0, 0, 0, 0, 0x02, 0x00, 0x08];

/// A Hello record that lists `tokens`: `2.4.0`, `atlas`, records up to
/// 1,048,576 bytes and the Hello page's monitor instance.
fn hello_record(tokens: &[&str]) -> Vec<u8> {
    let text = |text: &str| [&(text.len() as u32).to_be_bytes()[..], text.as_bytes()].concat();
    let mut record = vec![0x01];
    record.extend(text("2.4.0"));
    record.extend(text("atlas"));
    record.extend((tokens.len() as u32).to_be_bytes());
    tokens.iter().for_each(|token| record.extend(text(token)));
    record.extend(1_048_576u32.to_be_bytes());
    record.extend(wire::INSTANCE);
    record
}

/// A relay that lists `own`, linked by a stand-in that lists `theirs`,
/// with stream 1 opened and answered.
fn relay_streaming(own: &[&str], theirs: &[&str]) -> (RelayEnd, StandIn) {
    let hello = wire::relay_hello().listing(own.iter().copied()).unwrap();
    let mut relay = RelayEnd::new(wire::revision_1(), support::pairing::uninvited()).linking(
        relay_key(),
        vec![hub_key().public()],
        hello,
    );
    let mut stand_in = StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
    let hello = stand_in.record(&hello_record(theirs));
    let output = step(&mut relay, SECOND, Input::Bytes(&hello));
    assert_eq!(stand_in.open(&output.bytes).len(), 1, "the relay's Hello");
    let open = stand_in.unit(1, 0, &open_stream_record());
    step(&mut relay, LATER, Input::Bytes(&open));
    assert_eq!(relay.records(), [from_hub(1, open_stream())]);
    relay.send(&from_relay(1, stream_opened())).expect("opened");
    let output = step(&mut relay, LATER, Input::Tick);
    assert_eq!(
        stand_in.open(&output.bytes),
        [on(1, &stream_opened_record())]
    );
    (relay, stand_in)
}

/// A hub monitor that lists `own`, linked with a stand-in that lists
/// `theirs`, with stream 1 opened and answered.
fn hub_streaming(own: &[&str], theirs: &[&str]) -> (HubEnd, StandIn) {
    let hello = wire::hello().listing(own.iter().copied()).unwrap();
    let mut hub = HubEnd::dialling(wire::revision_1(), hub_key(), relay_key().public(), hello);
    let mut stand_in = StandIn::answering(&mut hub, [0x22; 32], &hello_record(own));
    let hello = stand_in.record(&hello_record(theirs));
    step(&mut hub, SECOND, Input::Bytes(&hello));
    assert!(matches!(hub.link(), Link::Established(_)));
    hub.send(&from_hub(1, open_stream())).expect("Open stream");
    let output = step(&mut hub, LATER, Input::Tick);
    assert_eq!(stand_in.open(&output.bytes), [on(1, &open_stream_record())]);
    let opened = stand_in.unit(1, 0, &stream_opened_record());
    step(&mut hub, LATER, Input::Bytes(&opened));
    assert_eq!(hub.records(), [from_relay(1, stream_opened())]);
    (hub, stand_in)
}

/// The Request page's examples: Yield, request 9, generation 3; and
/// Retake, request 9, generation 3, control period 2.
fn requests() -> Vec<(Request, Vec<u8>)> {
    let request = |arguments| Request { id: 9, arguments };
    vec![
        (
            request(Arguments::Yield(3)),
            hex("4e 00 00 00 00 00 00 00 09 00 00 00 00 00 00 00 03"),
        ),
        (
            request(Arguments::Retake(Retake {
                generation: 3,
                period: 2,
            })),
            hex("4f 00 00 00 00 00 00 00 09 00 00 00 00 00 00 00
                 03 00 00 00 00 00 00 00 02"),
        ),
    ]
}

/// A successful Response to request 9 on generation 3 with `answer`.
fn response(answer: Answer) -> Event {
    Event {
        generation: 3,
        data: Data::Response(Response {
            request_id: 9,
            outcome: 0,
            error: Error {
                origin: 0,
                code: String::new(),
                message: String::new(),
            },
            answer,
        }),
    }
}

/// The start of a Response record to request 9 on generation 3 whose
/// result tag is `tag`, with no error.
fn answered(tag: u8) -> String {
    format!(
        "81 00 00 00 00 00 00 00 03 00 00 00 00 00 00 00 09 00 00 00 00
         00 00 00 {tag:02x} 00 00 00 00 00 00 00 00 00 00 00 00"
    )
}

/// The three answers and the beginning of a last screen, each next to its
/// record: Yielded with changed 1; Retaken with changed 1, control period
/// 4 and restoration 5; Retake declined; and a last screen under control
/// period 2 and restoration 5 for 80 columns and 24 rows.
fn events() -> Vec<(Event, Vec<u8>)> {
    let retaken = AuthorityResult {
        changed: 1,
        period: 4,
        restoration_id: 5,
    };
    let last = Restoration {
        period: 2,
        restoration_id: 5,
        geometry: Geometry {
            columns: 80,
            rows: 24,
        },
    };
    vec![
        (
            response(Answer::Yielded(1)),
            hex(&format!("{} 01", answered(15))),
        ),
        (
            response(Answer::Retaken(retaken)),
            hex(&format!(
                "{} 01 00 00 00 00 00 00 00 04 00 00 00 00 00 00 00 05",
                answered(16)
            )),
        ),
        (response(Answer::RetakeDeclined), hex(&answered(17))),
        (
            Event {
                generation: 3,
                data: Data::LastScreenStart(last),
            },
            hex("91 00 00 00 00 00 00 00 03 00 00 00 00 00 00 00
                 02 00 00 00 00 00 00 00 05 00 00 00 50 00 00 00
                 18"),
        ),
    ]
}

/// With `yield-v1` in use, Yield and Retake cross as the records the
/// mechanical rule makes of their C structures: the hub monitor sends
/// exactly those bytes, and a relay that receives them takes the request.
#[test]
fn yield_and_retake_have_the_layout_of_their_structures() {
    for (request, bytes) in requests() {
        let record = from_hub(1, HubStream::Request(request));
        let (mut hub, mut stand_in) = hub_streaming(&[YIELD], &[YIELD]);
        hub.send(&record).expect("sent");
        let output = step(&mut hub, LATER, Input::Tick);
        assert_eq!(stand_in.open(&output.bytes), [on(1, &bytes)], "{record:?}");

        let (mut relay, mut stand_in) = relay_streaming(&[YIELD], &[YIELD]);
        let unit = stand_in.unit(1, 0, &bytes);
        let output = step(&mut relay, LATER, Input::Bytes(&unit));
        assert!(output.bytes.is_empty() && !output.close, "{record:?}");
        assert_eq!(relay.records(), [record]);
    }
}

/// With `yield-v1` in use, the answers of Yield and Retake and the
/// beginning of a last screen cross as the records the mechanical rule
/// makes of their C structures, both ways.
#[test]
fn their_answers_and_a_last_screen_have_the_layout_of_their_structures() {
    for (event, bytes) in events() {
        let record = from_relay(1, RelayStream::Event(event));
        let (mut relay, mut stand_in) = relay_streaming(&[YIELD], &[YIELD]);
        relay.send(&record).expect("sent");
        let output = step(&mut relay, LATER, Input::Tick);
        assert_eq!(stand_in.open(&output.bytes), [on(1, &bytes)], "{record:?}");

        let (mut hub, mut stand_in) = hub_streaming(&[YIELD], &[YIELD]);
        let unit = stand_in.unit(1, 0, &bytes);
        let output = step(&mut hub, LATER, Input::Bytes(&unit));
        assert!(output.bytes.is_empty() && !output.close, "{record:?}");
        assert_eq!(hub.records(), [record]);
    }
}

/// Each pair of token lists that leaves `yield-v1` out of use: neither
/// end lists it, only this end does, or only the other end does.
const UNUSED: [(&[&str], &[&str]); 3] = [(&[], &[]), (&[YIELD], &[]), (&[], &[YIELD])];

/// Without `yield-v1` in use, whichever end lacks it, an end sends none
/// of the capability's records: each is refused as not carried, and
/// nothing crosses.
#[test]
fn an_end_sends_none_of_them_without_the_capability_in_use() {
    for (own, theirs) in UNUSED {
        for (request, _) in requests() {
            let (mut hub, _) = hub_streaming(own, theirs);
            let record = from_hub(1, HubStream::Request(request));
            assert_eq!(hub.send(&record), Err(Refused::Uncarried), "{record:?}");
            assert!(step(&mut hub, LATER, Input::Tick).bytes.is_empty());
        }
        for (event, _) in events() {
            let (mut relay, _) = relay_streaming(own, theirs);
            let record = from_relay(1, RelayStream::Event(event));
            assert_eq!(relay.send(&record), Err(Refused::Uncarried), "{record:?}");
            assert!(step(&mut relay, LATER, Input::Tick).bytes.is_empty());
        }
    }
}

/// Without `yield-v1` in use, whichever end lacks it, one of the
/// capability's records that arrives is a protocol violation that ends
/// the link, as a record with an unknown tag is: it is not delivered.
#[test]
fn one_that_arrives_without_the_capability_in_use_ends_the_link() {
    for (own, theirs) in UNUSED {
        for (request, bytes) in requests() {
            let (mut relay, mut stand_in) = relay_streaming(own, theirs);
            let unit = stand_in.unit(1, 0, &bytes);
            let output = step(&mut relay, LATER, Input::Bytes(&unit));
            assert_eq!(stand_in.open(&output.bytes), [VIOLATION], "{request:?}");
            let left = Link::Ended(Ended::Left(RelayClose::ProtocolViolation));
            assert!(output.close && relay.link() == &left && relay.records().is_empty());
        }
        for (event, bytes) in events() {
            let (mut hub, mut stand_in) = hub_streaming(own, theirs);
            let unit = stand_in.unit(1, 0, &bytes);
            let output = step(&mut hub, LATER, Input::Bytes(&unit));
            assert_eq!(stand_in.open(&output.bytes), [VIOLATION], "{event:?}");
            let left = Link::Ended(Ended::Left(HubClose::ProtocolViolation));
            assert!(output.close && hub.link() == &left && hub.records().is_empty());
        }
    }
}

/// The capability changes nothing else: with it in use, and without, the
/// records link revision 1 always carried still cross.
#[test]
fn every_other_record_crosses_with_the_capability_and_without() {
    for (own, theirs) in UNUSED.into_iter().chain([(&[YIELD][..], &[YIELD][..])]) {
        let (request, bytes) = samples::requests().remove(1);
        let (mut relay, mut stand_in) = relay_streaming(own, theirs);
        let unit = stand_in.unit(1, 0, &bytes);
        step(&mut relay, LATER, Input::Bytes(&unit));
        assert_eq!(relay.records(), [from_hub(1, HubStream::Request(request))]);
        let (event, bytes) = samples::responses().remove(4);
        let record = from_relay(1, RelayStream::Event(event));
        relay.send(&record).expect("sent");
        let output = step(&mut relay, LATER, Input::Tick);
        assert_eq!(stand_in.open(&output.bytes), [on(1, &bytes)]);
    }
}
