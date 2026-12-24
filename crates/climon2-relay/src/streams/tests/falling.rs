//! A stream that falls behind over the fake client library (LIM-15, #2127;
//! ADR 0019): on a link with the `yield-v1` link capability in use, a
//! client that controls its session yields it before the relay leaves the
//! stream, as at a link's end (`parting`), and leaves once the Yield is
//! answered or has waited the relay's own `deadlines.operation_ms`. Every
//! other client leaves at once, as every client did before (LIM-11).
//! Time is the moment each pass is served at.
use super::parting::{YIELD, deliver, relays_yield, streaming, yielded};
use super::*;

/// The relay's `deadlines.delivery_stall_ms` here; a stream falls behind
/// once its events have waited three quarters of it, [`BEHIND`].
const STALL: u32 = 4000;
const BEHIND: u64 = 3000;
/// The relay's `deadlines.operation_ms` here: how long a Yield may go
/// unanswered.
const ANSWER: u64 = 5000;

/// Whether a link carries Yield, the families a stream's Open selected,
/// and whether its client controls its session.
type Case = (bool, &'static [&'static [u8]], bool);

fn at(millis: u64) -> Instant {
    climon2_platform::clock::epoch() + Duration::from_millis(millis)
}

fn relay() -> Relay {
    let mut relay = Relay::new(&["2.4.0"]);
    relay.embedding.limits.delivery_stall_ms = STALL;
    relay.embedding.limits.operation_ms = u32::try_from(ANSWER).unwrap();
    relay
}

/// Streams with stream 1 open to session `last` ([`streaming`]), whose
/// client `controls` its session or not, and whose one event has waited
/// for credit since the clock's origin: the pass at [`BEHIND`] finds it
/// fallen behind, and none before does.
fn waiting<'a>(
    relay: &'a Relay,
    link: &mut Link,
    last: u8,
    (carries, tokens, controls): Case,
) -> Streams<'a> {
    let mut streams = streaming(relay, link, last, carries, tokens);
    if controls {
        deliver(&mut streams, link, last, vec![plain(native::GRANTED)]);
    }
    link.sent.clear();
    link.credit.insert(1, 0);
    let fake = the_fake(last);
    fake.deliver(vec![display(b"one")]);
    served_at(&mut streams, link, at(0), |_, _| {
        fake.state().queue.is_empty()
    });
    serve(&mut streams, link, at(BEHIND - 1));
    assert!(!shut_down(fake), "left early");
    assert_eq!(submits(fake).len(), 1, "yielded early");
    streams
}

/// The client of session `last` delivers `records`, and the streams,
/// served at `now`, take them.
fn deliver_at(
    streams: &mut Streams<'_>,
    link: &mut Link,
    (last, now): (u8, Instant),
    records: Vec<Record>,
) {
    let fake = the_fake(last);
    fake.deliver(records);
    served_at(streams, link, now, |_, _| fake.state().queue.is_empty());
}

/// Serves until stream 1 has ended, and holds that it ended as fallen
/// behind, asking for the passive retry of LIM-11, and that nothing else
/// was sent on it since it began to wait.
fn ends_fallen_behind(streams: &mut Streams<'_>, link: &mut Link, now: Instant) {
    served_at(streams, link, now, |_, link| has(link, 1));
    assert_eq!(link.on(1), [stopped(EndReason::FellBehind)]);
}

/// LIM-15: a client that controls its session when its stream falls
/// behind yields the session, as the request after the hub monitor's
/// last, and is not asked to leave until the Yield is answered. What it
/// delivers meanwhile is dropped, and another stream of the link carries
/// on. Then it leaves, and its stream ends as fallen behind, asking for a
/// passive retry.
#[test]
fn lim_15_a_controlled_stream_that_falls_behind_yields_before_it_leaves() {
    let relay = relay();
    let mut link = Link::default();
    let mut streams = waiting(&relay, &mut link, 0xa0, (true, YIELD, true));
    streams.hear(vec![open(2, 0xa1)], advertised, &mut link);
    served_at(&mut streams, &mut link, at(BEHIND - 1), |_, link| {
        has(link, 1)
    });
    assert_eq!(link.on(2), [opened()]);
    let fake = the_fake(0xa0);

    let log = logged(|| serve(&mut streams, &mut link, at(BEHIND)));
    assert_eq!(submits(fake).last(), Some(&relays_yield(2)));
    let session = crate::advertise::tests::id(0xa0);
    for said in [
        "session stream fell behind",
        "session yielded as its stream fell behind",
    ] {
        assert!(log.contains(&format!("{said} session={session}")), "{log}");
    }
    assert!(!shut_down(fake), "left before its Yield was answered");

    // Another stream is served in the same passes, and what the client
    // that is being left delivers goes nowhere.
    the_fake(0xa1).deliver(vec![display(b"other")]);
    let later = at(BEHIND + ANSWER - 1);
    deliver_at(
        &mut streams,
        &mut link,
        (0xa0, later),
        vec![display(b"late")],
    );
    assert_eq!(link.on(2), [shown(b"other")]);
    deliver_at(&mut streams, &mut link, (0xa0, later), vec![yielded(1)]);
    assert!(!shut_down(fake), "left on another request's answer");
    assert_eq!(link.on(1), []);

    deliver_at(&mut streams, &mut link, (0xa0, later), vec![yielded(2)]);
    assert!(shut_down(fake));
    ends_fallen_behind(&mut streams, &mut link, later);
    assert_eq!(submits(fake).len(), 2, "one Yield, never repeated");
    assert!(!shut_down(the_fake(0xa1)), "the other stream carries on");
    streams.close();
    served(&mut streams, &mut link, |streams, _| streams.idle());
}

/// LIM-15: a Yield that is not answered holds the leaving up no longer
/// than the relay's own `deadlines.operation_ms` from the moment the
/// stream fell behind: not a moment before, the client is asked to leave
/// without it.
#[test]
fn lim_15_an_unanswered_yield_does_not_hold_up_the_leaving() {
    let relay = relay();
    let mut link = Link::default();
    let mut streams = waiting(&relay, &mut link, 0xa2, (true, YIELD, true));
    let fake = the_fake(0xa2);
    serve(&mut streams, &mut link, at(BEHIND));
    assert_eq!(submits(fake).last(), Some(&relays_yield(2)));
    serve(&mut streams, &mut link, at(BEHIND + ANSWER - 1));
    assert!(!shut_down(fake), "left early");
    let log = logged(|| serve(&mut streams, &mut link, at(BEHIND + ANSWER)));
    assert!(shut_down(fake), "the wait has no end");
    assert!(
        log.contains("yield unanswered; leaving the session"),
        "{log}"
    );
    ends_fallen_behind(&mut streams, &mut link, at(BEHIND + ANSWER));
    streams.close();
    served(&mut streams, &mut link, |streams, _| streams.idle());
}

/// LIM-15: today's behaviour stays wherever no Yield is owed: on a link
/// without the capability in use, for a client whose Open did not select
/// `yield-v1`, and for one that does not control its session. Each is
/// asked to leave at the moment its stream falls behind and submits no
/// Yield.
#[test]
fn lim_15_every_other_stream_that_falls_behind_is_left_at_once() {
    let cases: [(u8, Case); 3] = [
        (0xa3, (false, YIELD, true)),
        (0xa4, (true, &[b"status-v1"], true)),
        (0xa5, (true, YIELD, false)),
    ];
    for (last, case) in cases {
        let relay = relay();
        let mut link = Link::default();
        let mut streams = waiting(&relay, &mut link, last, case);
        let fake = the_fake(last);
        serve(&mut streams, &mut link, at(BEHIND));
        assert!(shut_down(fake), "session {last:#04x} waits");
        assert_eq!(submits(fake).len(), 1, "session {last:#04x} yields");
        ends_fallen_behind(&mut streams, &mut link, at(BEHIND));
        streams.close();
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }
}

/// LIM-15: a Yield the library does not accept is not waited for.
#[test]
fn lim_15_a_yield_the_library_refuses_is_not_waited_for() {
    let relay = relay();
    let mut link = Link::default();
    script(
        0xa6,
        Script {
            submit_fails: true,
            ..Script::default()
        },
    );
    let mut streams = waiting(&relay, &mut link, 0xa6, (true, YIELD, true));
    let fake = the_fake(0xa6);
    serve(&mut streams, &mut link, at(BEHIND));
    // The library accepted no request, so the Yield was request 1.
    assert_eq!(submits(fake).last(), Some(&relays_yield(1)));
    assert!(shut_down(fake));
    ends_fallen_behind(&mut streams, &mut link, at(BEHIND));
    streams.close();
    served(&mut streams, &mut link, |streams, _| streams.idle());
}

/// LIM-15: while the relay waits for the answer to its Yield, the stream
/// is already being left. Nothing more the hub monitor asks on it is
/// submitted or answered, so no later request can take control back or
/// use the Yield's ID, and a Close stream does not cut the wait short.
#[test]
fn lim_15_nothing_more_is_submitted_on_a_stream_being_left() {
    let relay = relay();
    let mut link = Link::default();
    let mut streams = waiting(&relay, &mut link, 0xa7, (true, YIELD, true));
    let fake = the_fake(0xa7);
    serve(&mut streams, &mut link, at(BEHIND));
    let take = |id| {
        on(
            1,
            HubStream::Request(Request {
                id,
                arguments: Arguments::TakeControl(GENERATION),
            }),
        )
    };
    streams.hear(vec![take(2), take(3)], advertised, &mut link);
    streams.hear(vec![on(1, HubStream::Close)], advertised, &mut link);
    serve(&mut streams, &mut link, at(BEHIND));
    assert_eq!(submits(fake).len(), 2, "{:?}", submits(fake));
    assert_eq!(link.on(1), [], "nothing is refused either");
    assert!(!shut_down(fake), "a Close cut the wait short");
    deliver_at(
        &mut streams,
        &mut link,
        (0xa7, at(BEHIND)),
        vec![yielded(2)],
    );
    assert!(shut_down(fake));
    ends_fallen_behind(&mut streams, &mut link, at(BEHIND));
    streams.close();
    served(&mut streams, &mut link, |streams, _| streams.idle());
}

/// LIM-15: the link ends while the relay waits for the answer to the
/// Yield of a stream that fell behind. The client is not asked to yield a
/// second time, and still leaves once the one Yield is answered, or has
/// waited its limit from when the stream fell behind.
#[test]
fn lim_15_a_link_that_ends_meanwhile_asks_for_no_second_yield() {
    for answered in [true, false] {
        let last = [0xa8, 0xa9][usize::from(answered)];
        let relay = relay();
        let mut link = Link::default();
        let mut streams = waiting(&relay, &mut link, last, (true, YIELD, true));
        let fake = the_fake(last);
        serve(&mut streams, &mut link, at(BEHIND));
        link.linked_off = true;
        streams.close();
        serve(&mut streams, &mut link, at(BEHIND + ANSWER - 1));
        assert_eq!(submits(fake).len(), 2, "{:?}", submits(fake));
        assert!(!shut_down(fake), "left before its Yield was answered");
        if answered {
            let now = (last, at(BEHIND + ANSWER - 1));
            deliver_at(&mut streams, &mut link, now, vec![yielded(2)]);
        } else {
            serve(&mut streams, &mut link, at(BEHIND + ANSWER));
        }
        assert!(shut_down(fake));
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }
}
