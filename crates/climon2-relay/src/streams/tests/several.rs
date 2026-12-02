//! The session streams of several linked monitors of one hub home (#708;
//! spec #705): one relay's embedding and admission, and a connection's
//! streams for each linked monitor, over the fake client library.
//! Expectations come from the relay admission resolution (#684, A5, A10
//! and A11).

use super::*;

/// One client of the defaults, as admission reserves it.
const CLIENT: u64 = 262_144 + 3 * 1_048_576 + 2 * 2_097_152;
/// A release's configured reservation.
const RELEASE: u64 = 64 * 1_048_576;

/// A relay whose admission has room for one release and `clients` clients.
fn relay(clients: u64) -> Relay {
    let mut relay = Relay::new(&["2.4.0"]);
    let settings = climon2_core::config::Admission {
        total_bytes: RELEASE + clients * CLIENT,
        ..climon2_core::config::RelayLimits::default().admission()
    };
    relay.embedding.admitting = Arc::new(Admitting::counting(settings, 1 << 20, || 4096));
    relay
}

/// HOME-05 and LIM-09 as amended (A5): `relay.limits` is one budget shared
/// by every linked monitor, first come first served. Once one monitor's
/// stream has taken the room, another monitor's stream is refused as
/// "relay out of resources", on its own connection only: the first
/// monitor's link and stream carry on and hear nothing of it. Once the
/// first monitor's client is joined, its room admits the other's.
#[test]
fn home_05_one_budget_is_shared_and_a_refusal_reaches_its_monitor_only() {
    let relay = relay(1);
    let mut first = (Streams::new(&relay.embedding, 0), Link::default());
    let mut second = (Streams::new(&relay.embedding, 1), Link::default());
    first.0.hear(vec![open(1, 0x70)], advertised, &mut first.1);
    served(&mut first.0, &mut first.1, |_, link| has(link, 1));
    assert_eq!(first.1.on(1), [opened()]);

    second
        .0
        .hear(vec![open(1, 0x71)], advertised, &mut second.1);
    let short = format!("not enough memory: {CLIENT} bytes needed, 0 bytes available");
    assert_eq!(
        second.1.on(1),
        [RelayStream::Refused(StreamRefused {
            cause: Cause::OutOfResources,
            error: Error {
                origin: native::ORIGIN_LIBRARY,
                code: String::new(),
                message: short,
            },
        })]
    );
    the_fake(0x70).deliver(vec![display(b"still")]);
    served(&mut first.0, &mut first.1, |_, link| has(link, 1));
    assert_eq!(first.1.sent.len(), 1, "only its own stream's record");
    assert_eq!(first.1.on(1), [shown(b"still")]);

    first
        .0
        .hear(vec![on(1, HubStream::Close)], advertised, &mut first.1);
    served(&mut first.0, &mut first.1, |streams, link| {
        streams.idle() && has(link, 1)
    });
    assert_eq!(first.1.on(1), [closed(EndReason::ClientEnded)]);
    second
        .0
        .hear(vec![open(2, 0x71)], advertised, &mut second.1);
    served(&mut second.0, &mut second.1, |_, link| has(link, 1));
    assert_eq!(second.1.on(2), [opened()]);
    second.0.close();
    served(&mut second.0, &mut second.1, |streams, _| streams.idle());
}

/// HOME-01 and HOME-02 at the relay (A10, A11): two linked monitors that
/// open the same session each get a client instance of their own, each
/// counted against `relay.limits`, with nothing shared: what one client
/// shows reaches its own monitor only. When one monitor's connection ends
/// the relay leaves that connection's client and no other.
#[test]
fn two_linked_monitors_on_one_session_each_have_their_own_client() {
    let relay = relay(2);
    let mut first = (Streams::new(&relay.embedding, 0), Link::default());
    let mut second = (Streams::new(&relay.embedding, 1), Link::default());
    first.0.hear(vec![open(1, 0x72)], advertised, &mut first.1);
    served(&mut first.0, &mut first.1, |_, link| has(link, 1));
    assert_eq!(first.1.on(1), [opened()]);
    let ones = the_fake(0x72);
    second
        .0
        .hear(vec![open(1, 0x72)], advertised, &mut second.1);
    served(&mut second.0, &mut second.1, |_, link| has(link, 1));
    assert_eq!(second.1.on(1), [opened()]);
    let others = the_fake(0x72);
    assert!(!ptr::eq(ones, others), "one client for both monitors");

    let mut third = (Streams::new(&relay.embedding, 2), Link::default());
    third.0.hear(vec![open(1, 0x72)], advertised, &mut third.1);
    let [RelayStream::Refused(refused)] = &third.1.on(1)[..] else {
        panic!("a third client was admitted");
    };
    assert_eq!(
        refused.cause,
        Cause::OutOfResources,
        "each client is counted"
    );

    others.deliver(vec![display(b"second")]);
    served(&mut second.0, &mut second.1, |_, link| has(link, 1));
    assert_eq!(second.1.on(1), [shown(b"second")]);
    assert!(first.1.sent.is_empty(), "{:?}", first.1.sent);

    first.0.close();
    served(&mut first.0, &mut first.1, |streams, _| streams.idle());
    assert!(ones.calls().contains(&"destroy".to_owned()));
    assert!(!others.calls().contains(&"destroy".to_owned()));
    others.deliver(vec![display(b"still")]);
    served(&mut second.0, &mut second.1, |_, link| has(link, 1));
    assert_eq!(second.1.on(1), [shown(b"still")]);
    second.0.close();
    served(&mut second.0, &mut second.1, |streams, _| streams.idle());
}
