//! A link's end over the fake client library (#1312; ADR 0019): on a link
//! with the `yield-v1` link capability in use, a client that controls its
//! session, or awaits control of it, yields the session before it leaves,
//! and leaves once the Yield is answered or has waited the relay's own
//! `deadlines.operation_ms`. Every other client leaves at once, as every
//! client did before the capability.
use super::*;
use climon2_link::client;

/// The link capabilities of a link with `yield-v1` in use.
fn carried() -> BTreeSet<String> {
    [client::YIELD.to_owned()].into()
}

/// A successful Response to request `id` whose result `tag` selects.
fn answered(id: u64, tag: u32, result: native::ResponseResult) -> Record {
    let mut record = plain(native::RESPONSE);
    record.data.response = native::Response {
        request_id: id,
        outcome: native::OK,
        result_tag: tag,
        error: native::Error {
            origin: native::ORIGIN_NONE,
            reserved: 0,
            code: NONE,
            message: NONE,
        },
        result,
    };
    record
}

/// The answer to monitor Open, request 1, that selected `tokens`.
pub(crate) fn opened_with(tokens: &'static [&'static [u8]]) -> Record {
    let selected: Vec<Bytes> = tokens.iter().map(|token| counted(token)).collect();
    let selected: &'static [Bytes] = Box::leak(selected.into_boxed_slice());
    let opened = native::Opened {
        connection_id: native::Guid { bytes: [7; 16] },
        selected: native::Tokens {
            data: selected.as_ptr(),
            count: selected.len() as u64,
        },
    };
    answered(1, native::OPENED, native::ResponseResult { opened })
}

/// A Yielded answer to request `id`.
pub(crate) fn yielded(id: u64) -> Record {
    answered(id, native::YIELDED, native::ResponseResult { changed: 1 })
}

/// Streams of a link with `yield-v1` in use or not, with stream 1 open
/// to session `last`, whose monitor Open, request 1, went in and was
/// answered selecting `tokens`.
fn streaming<'a>(
    relay: &'a Relay,
    link: &mut Link,
    last: u8,
    carries: bool,
    tokens: &'static [&'static [u8]],
) -> Streams<'a> {
    let mut streams = Streams::new(&relay.embedding, 0);
    if carries {
        streams.carrying(&carried());
    }
    streams.hear(vec![open(1, last)], advertised, link);
    served(&mut streams, link, |_, link| has(link, 1));
    streams.hear(vec![on(1, monitor_open())], advertised, link);
    deliver(&mut streams, link, last, vec![opened_with(tokens)]);
    streams
}

/// The client of session `last` delivers `records`, and the streams take
/// them.
fn deliver(streams: &mut Streams<'_>, link: &mut Link, last: u8, records: Vec<Record>) {
    let fake = the_fake(last);
    fake.deliver(records);
    served(streams, link, |_, _| fake.state().queue.is_empty());
}

pub(crate) const YIELD: &[&[u8]] = &[b"status-v1", b"yield-v1"];

/// The Yield the relay submits itself as request `id`.
fn relays_yield(id: u64) -> String {
    format!("submit tag {} id {id}", native::YIELD)
}

/// A client that controls its session when its link ends yields it, as
/// the request after the hub monitor's last, and is not asked to leave
/// until the Yield is answered. Then it leaves, and its stream ends.
#[test]
fn a_client_that_controls_its_session_yields_it_before_it_leaves() {
    let relay = Relay::new(&["2.4.0"]);
    let mut link = Link::default();
    let mut streams = streaming(&relay, &mut link, 0x90, true, YIELD);
    deliver(&mut streams, &mut link, 0x90, vec![plain(native::GRANTED)]);
    let fake = the_fake(0x90);
    link.linked_off = true;
    let log = logged(|| streams.close());
    assert_eq!(submits(fake).last(), Some(&relays_yield(2)));
    let said = format!(
        "session yielded as its link ended session={}",
        crate::advertise::tests::id(0x90)
    );
    assert!(log.contains(&said), "{log}");
    for _ in 0..5 {
        serve(&mut streams, &mut link, climon2_platform::clock::epoch());
    }
    assert!(!shut_down(fake), "left before its Yield was answered");
    assert!(!streams.idle());

    // Another request's answer is not the Yield's.
    deliver(&mut streams, &mut link, 0x90, vec![yielded(1)]);
    assert!(!shut_down(fake), "left on another request's answer");
    deliver(&mut streams, &mut link, 0x90, vec![yielded(2)]);
    assert!(shut_down(fake));
    served(&mut streams, &mut link, |streams, _| streams.idle());
    assert_eq!(submits(fake).len(), 2, "one Yield, never repeated");
}

/// A client that awaits the answer to a Take control when its link ends
/// may come to control its session, so it yields too, after that request.
#[test]
fn a_client_awaiting_control_yields_before_it_leaves() {
    let relay = Relay::new(&["2.4.0"]);
    let mut link = Link::default();
    let mut streams = streaming(&relay, &mut link, 0x91, true, YIELD);
    let take = HubStream::Request(Request {
        id: 5,
        arguments: Arguments::TakeControl(GENERATION),
    });
    streams.hear(vec![on(1, take)], advertised, &mut link);
    let fake = the_fake(0x91);
    link.linked_off = true;
    streams.close();
    assert_eq!(submits(fake).last(), Some(&relays_yield(6)));
    assert!(!shut_down(fake));
    deliver(&mut streams, &mut link, 0x91, vec![yielded(6)]);
    served(&mut streams, &mut link, |streams, _| streams.idle());
}

/// Today's behaviour stays wherever the Yield is not owed: on a link
/// without the capability in use, for a client whose Open did not select
/// `yield-v1`, and for one that does not control its session. Each is
/// asked to leave at once and submits no Yield.
#[test]
fn every_other_client_leaves_at_once() {
    let cases: [(u8, bool, &'static [&'static [u8]], bool); 3] = [
        (0x92, false, YIELD, true),
        (0x93, true, &[b"status-v1"], true),
        (0x94, true, YIELD, false),
    ];
    for (last, carries, tokens, controls) in cases {
        let relay = Relay::new(&["2.4.0"]);
        let mut link = Link::default();
        let mut streams = streaming(&relay, &mut link, last, carries, tokens);
        if controls {
            deliver(&mut streams, &mut link, last, vec![plain(native::GRANTED)]);
        }
        let fake = the_fake(last);
        link.linked_off = true;
        streams.close();
        assert!(shut_down(fake), "session {last:#04x} waits");
        assert_eq!(submits(fake).len(), 1, "session {last:#04x} yields");
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }
}

/// A client whose hub monitor yielded the session no longer controls it,
/// though no revocation follows a Yield: the relay shows it so, records
/// the loss, and the client leaves at once when the link ends.
#[test]
fn a_session_the_hub_monitor_yielded_is_not_yielded_again() {
    let relay = Relay::new(&["2.4.0"]);
    let mut link = Link::default();
    let mut streams = streaming(&relay, &mut link, 0x95, true, YIELD);
    deliver(&mut streams, &mut link, 0x95, vec![plain(native::GRANTED)]);
    let controls = |streams: &Streams<'_>| streams.sessions()[0].controls;
    assert!(controls(&streams));
    let log = logged(|| deliver(&mut streams, &mut link, 0x95, vec![yielded(4)]));
    assert!(!controls(&streams));
    assert!(
        log.contains("hub monitor lost control of a session"),
        "{log}"
    );
    // A Yield that found nothing to give up is no loss.
    let log = logged(|| deliver(&mut streams, &mut link, 0x95, vec![yielded(5)]));
    assert!(!log.contains("lost control"), "{log}");
    let fake = the_fake(0x95);
    link.linked_off = true;
    streams.close();
    assert!(shut_down(fake));
    assert_eq!(submits(fake).len(), 1);
    served(&mut streams, &mut link, |streams, _| streams.idle());
}

/// A Yield the library does not accept is not waited for: the client is
/// asked to leave at once.
#[test]
fn a_yield_the_library_refuses_is_not_waited_for() {
    let relay = Relay::new(&["2.4.0"]);
    let mut link = Link::default();
    script(
        0x96,
        Script {
            submit_fails: true,
            ..Script::default()
        },
    );
    let mut streams = streaming(&relay, &mut link, 0x96, true, YIELD);
    deliver(&mut streams, &mut link, 0x96, vec![plain(native::GRANTED)]);
    let fake = the_fake(0x96);
    link.linked_off = true;
    streams.close();
    // The library accepted no request, so the Yield was request 1.
    assert_eq!(submits(fake).last(), Some(&relays_yield(1)));
    assert!(shut_down(fake));
    served(&mut streams, &mut link, |streams, _| streams.idle());
}

/// A Yield that is not answered is waited for no longer than the relay's
/// own `deadlines.operation_ms`, on the clock the relay serves its streams
/// by: not a moment before, the client is asked to leave without it.
#[test]
fn an_unanswered_yield_is_waited_for_no_longer_than_a_command_may_take() {
    let mut relay = Relay::new(&["2.4.0"]);
    relay.embedding.limits.operation_ms = 5000;
    let mut link = Link::default();
    let mut streams = streaming(&relay, &mut link, 0x97, true, YIELD);
    deliver(&mut streams, &mut link, 0x97, vec![plain(native::GRANTED)]);
    let fake = the_fake(0x97);
    link.linked_off = true;
    streams.close();
    let start = climon2_platform::clock::epoch();
    let at = |millis| start + Duration::from_millis(millis);
    serve(&mut streams, &mut link, at(1000));
    serve(&mut streams, &mut link, at(5999));
    assert!(!shut_down(fake), "left early");
    let log = logged(|| serve(&mut streams, &mut link, at(6000)));
    assert!(shut_down(fake), "the wait has no end");
    assert!(
        log.contains("yield unanswered; leaving the session"),
        "{log}"
    );
    served_at(&mut streams, &mut link, at(6000), |streams, _| {
        streams.idle()
    });
}
