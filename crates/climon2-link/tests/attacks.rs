//! The on-path proxy and the link peer stand-in against a link connection
//! at the Link layer (#494): SEC-02, SEC-03 and the second half of SEC-04,
//! and a forgotten key's half of SEC-09 (#507).

mod samples;
mod support;
mod wire;

use climon2_link::{
    Advertisement, End, Ended, HubEnd, HubRecord, Input, Link, MonitorInstance, RelayClose,
    RelayEnd, RelayRecord, Time,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{Harness, Seeded};
use wire::{
    HANDSHAKE_REPLY, INITIATION, NANOSECOND, OnPath, REPLY, REQUEST, SECOND, StandIn, Way, hub_end,
    hub_key, key, paired, relay_end, relay_key, step, units,
};

/// The two ends of one remembered pairing, joined through an on-path proxy
/// that changes nothing until a test gives it an edit, and linked.
fn linked() -> Harness<HubEnd, OnPath<RelayEnd>> {
    let (hub, relay) = paired();
    let mut harness = Harness::new(hub, OnPath::new(relay));
    harness.run();
    assert!(matches!(harness.hub.link(), Link::Established(_)));
    harness
}

/// Open stream for `stream`: a record of one unit from the hub monitor.
fn open(stream: u32) -> HubRecord {
    samples::from_hub(stream, samples::open_stream())
}

/// An advertisement of the session `id`: a record of one unit from the
/// relay.
fn session(id: u8) -> RelayRecord {
    samples::advertise(Advertisement::Session(samples::session_with([id; 16])))
}

/// What the relay or the hub monitor took, as text that both can be
/// compared by.
fn taken(harness: &mut Harness<HubEnd, OnPath<RelayEnd>>, way: Way) -> Vec<String> {
    match way {
        Way::ToRelay => harness
            .relay
            .end
            .records()
            .iter()
            .map(|r| format!("{r:?}"))
            .collect(),
        Way::ToHub => harness
            .hub
            .records()
            .iter()
            .map(|r| format!("{r:?}"))
            .collect(),
    }
}

/// What the proxy does to the units of one batch.
type UnitEdit = fn(Vec<Vec<u8>>) -> Vec<Vec<u8>>;

/// The edits of SEC-02, each with the records that may still arrive: only
/// the first of two units, when the proxy repeats it.
fn sec_02_edits() -> Vec<(&'static str, UnitEdit, usize)> {
    vec![
        (
            "flips a bit",
            |mut units| {
                units[0][9] ^= 0x10;
                units
            },
            0,
        ),
        (
            "truncates",
            |mut units| {
                let unit = &mut units[0];
                unit.pop();
                let length = (unit.len() - 2) as u16;
                unit[..2].copy_from_slice(&length.to_be_bytes());
                units
            },
            0,
        ),
        ("drops", |units| units[1..].to_vec(), 0),
        (
            "reorders",
            |units| vec![units[1].clone(), units[0].clone()],
            0,
        ),
        (
            "duplicates",
            |units| vec![units[0].clone(), units[0].clone(), units[1].clone()],
            1,
        ),
        (
            "injects",
            |units| {
                let mut forged = vec![0x00, 0x15];
                forged.extend([0x5a; 21]);
                [vec![forged], units].concat()
            },
            0,
        ),
    ]
}

/// SEC-02: the proxy alters the units of an established link, each way. No
/// altered, repeated or out-of-order unit is delivered as a record: the
/// receiving end ends the link as lost and closes, and so does the other
/// end when the byte stream closes.
#[test]
fn sec_02_an_altered_unit_ends_the_link_and_delivers_nothing() {
    for way in [Way::ToRelay, Way::ToHub] {
        for (name, edit, delivered) in sec_02_edits() {
            let mut harness = linked();
            harness.relay.edit = Box::new(move |seen, bytes| match seen == way {
                true => edit(units(&bytes)).concat(),
                false => bytes,
            });
            let expected = match way {
                Way::ToRelay => {
                    harness.hub.send(&open(1)).expect("sent");
                    harness.hub.send(&open(2)).expect("sent");
                    format!("{:?}", open(1))
                }
                Way::ToHub => {
                    harness.relay.end.send(&session(1)).expect("sent");
                    harness.relay.end.send(&session(2)).expect("sent");
                    format!("{:?}", session(1))
                }
            };
            harness.run();

            let received = taken(&mut harness, way);
            assert_eq!(received, [expected][..delivered], "{way:?} {name}");
            assert_eq!(
                harness.hub.link(),
                &Link::Ended(Ended::Lost),
                "{way:?} {name}"
            );
            let relay = harness.relay.end.link();
            assert_eq!(relay, &Link::Ended(Ended::Lost), "{way:?} {name}");
            assert!(
                harness.hub_closed() && harness.relay_closed(),
                "{way:?} {name}"
            );
        }
    }
}

/// SEC-02: a byte stream that closes part-way through a unit delivers none
/// of it and ends the link as lost.
#[test]
fn sec_02_a_unit_cut_off_by_a_close_delivers_nothing() {
    let mut harness = linked();
    harness.relay.edit = Box::new(|way, mut bytes| {
        if way == Way::ToRelay {
            bytes.truncate(bytes.len() - 1);
        }
        bytes
    });
    harness.hub.send(&open(1)).expect("sent");
    harness.run();
    let now = harness.now();
    let output = harness.relay.step(now, Input::Closed, &mut Seeded::new(0));

    assert!(output.close && output.bytes.is_empty());
    assert!(harness.relay.end.records().is_empty());
    assert_eq!(harness.relay.end.link(), &Link::Ended(Ended::Lost));
}

/// Every batch of bytes the hub monitor sent, in order, through a proxy
/// that recorded them.
type Recorded = Rc<RefCell<Vec<Vec<u8>>>>;

/// A whole connection of one remembered pairing, with every batch the hub
/// monitor sent recorded, up to and including one record after the link.
fn recorded_connection() -> Recorded {
    let recorded = Recorded::default();
    let (hub, relay) = paired();
    let mut on_path = OnPath::new(relay);
    let into = Rc::clone(&recorded);
    on_path.edit = Box::new(move |way, bytes| {
        if way == Way::ToRelay {
            into.borrow_mut().push(bytes.clone());
        }
        bytes
    });
    let mut harness = Harness::new(hub, on_path);
    harness.run();
    harness.hub.send(&open(1)).expect("sent");
    harness.run();
    assert_eq!(harness.relay.end.records(), [open(1)]);
    recorded
}

/// SEC-03: a recorded handshake initiation, replayed alone to the relay,
/// decrypts and gets a handshake reply, because the opening exchange is
/// the same. The relay treats nothing as linked, and when no Hello comes it
/// closes at 30 seconds from accepting, without a byte more.
#[test]
fn sec_03_a_replayed_handshake_initiation_links_nothing() {
    let recorded = recorded_connection();
    let recorded = recorded.borrow();
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);

    step(&mut relay, Duration::ZERO, Input::Tick);
    assert_eq!(recorded[0], REQUEST);
    assert_eq!(
        step(&mut relay, Duration::ZERO, Input::Bytes(&recorded[0])).bytes,
        REPLY
    );
    assert_eq!(recorded[1].len(), INITIATION);
    let output = step(&mut relay, SECOND, Input::Bytes(&recorded[1]));
    assert_eq!(output.bytes.len(), HANDSHAKE_REPLY);
    assert_eq!(output.deadline, Some(Time::since_start(30 * SECOND)));
    assert_eq!(relay.link(), &Link::Pending);

    let output = step(&mut relay, 30 * SECOND - NANOSECOND, Input::Tick);
    assert!(!output.close && output.bytes.is_empty());
    let output = step(&mut relay, 30 * SECOND, Input::Tick);
    assert!(output.close && output.bytes.is_empty());
    assert_eq!(relay.link(), &Link::Ended(Ended::Failed));
    assert!(relay.records().is_empty());
}

/// SEC-03: a whole recorded connection, replayed batch by batch, delivers
/// nothing: the recorded Hello was sealed for the recorded relay's
/// ephemeral key, not this one's. The relay closes without a byte in
/// answer to it, and a link it already holds carries on untouched.
#[test]
fn sec_03_a_replayed_connection_delivers_nothing() {
    let recorded = recorded_connection();
    let mut existing = linked();
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);

    let mut sent = step(&mut relay, Duration::ZERO, Input::Tick).bytes;
    let mut closed = false;
    for batch in recorded.borrow().iter() {
        let output = step(&mut relay, Duration::ZERO, Input::Bytes(batch));
        sent.extend(output.bytes);
        closed = output.close;
        if closed {
            break;
        }
    }

    assert!(closed);
    assert_eq!(
        sent.len(),
        REPLY.len() + HANDSHAKE_REPLY,
        "nothing after the reply"
    );
    assert!(relay.records().is_empty());
    assert_eq!(relay.link(), &Link::Ended(Ended::Failed));
    existing.hub.send(&open(1)).expect("sent");
    existing.run();
    assert_eq!(existing.relay.end.records(), [open(1)]);
}

/// The plaintext of a Close record that gives `code`, as one unit on
/// stream 0.
fn close_unit(code: u16) -> Vec<u8> {
    let [high, low] = code.to_be_bytes();
    vec![0, 0, 0, 0, 0, 0x02, high, low]
}

/// SEC-04: a stand-in that completes the handshake with a key the relay
/// does not remember gets the handshake reply, then, in answer to its
/// Hello, one Close with "not paired" and nothing else: no Hello, so no
/// name and no release.
#[test]
fn sec_04_an_unknown_key_gets_only_close_not_paired() {
    let mut relay = relay_end(relay_key(), &[key(0x77).public()]);
    let mut stand_in = StandIn::dial(&mut relay, [0x55; 32], relay_key().public());
    assert_eq!(relay.link(), &Link::Pending);

    let hello = stand_in.record(&wire::HELLO);
    let output = step(&mut relay, SECOND, Input::Bytes(&hello));

    assert!(output.close);
    assert_eq!(stand_in.open(&output.bytes), [close_unit(4)]);
    assert_eq!(
        relay.link(),
        &Link::Ended(Ended::Left(RelayClose::NotPaired))
    );
}

/// SEC-09 (T10-11): a hub monitor the relay has forgotten still holds its
/// keypair and completes the handshake, but gets only "not paired": the
/// relay remembers its key no longer. The same key links while it is
/// remembered.
#[test]
fn sec_09_a_forgotten_key_gets_only_not_paired() {
    let thief = key(0x66);
    let hub = || hub_end(thief.clone(), relay_key().public());
    let mut remembered = Harness::new(hub(), relay_end(relay_key(), &[thief.public()]));
    remembered.run();
    assert!(matches!(remembered.hub.link(), Link::Established(_)));

    let mut forgotten = Harness::new(hub(), relay_end(relay_key(), &[hub_key().public()]));
    forgotten.run();
    assert_eq!(
        forgotten.hub.link(),
        &Link::Ended(Ended::Closed(RelayClose::NotPaired))
    );
    assert_eq!(
        forgotten.relay.link(),
        &Link::Ended(Ended::Left(RelayClose::NotPaired))
    );
}

/// The control: the same stand-in with a remembered key gets the relay's
/// Hello.
#[test]
fn a_remembered_key_gets_the_relays_hello() {
    let mut relay = relay_end(relay_key(), &[key(0x55).public()]);
    let mut stand_in = StandIn::dial(&mut relay, [0x55; 32], relay_key().public());

    let hello = stand_in.record(&wire::HELLO);
    let output = step(&mut relay, SECOND, Input::Bytes(&hello));

    assert!(!output.close);
    let relay_hello = [&[0, 0, 0, 0, 0][..], &wire::relay_hello_record()].concat();
    assert_eq!(stand_in.open(&output.bytes), [relay_hello]);
    assert!(matches!(relay.link(), Link::Established(peer) if peer.key == key(0x55).public()));
}

/// Dials `relay` as the hub monitor whose static private key is `byte` 32
/// times, sends its Hello and gives what the relay answered: the plaintext
/// of each unit, and whether it closed.
fn answer_to(mut relay: RelayEnd, byte: u8) -> (RelayEnd, Vec<Vec<u8>>, bool) {
    let mut stand_in = StandIn::dial(&mut relay, [byte; 32], relay_key().public());
    let hello = stand_in.record(&wire::HELLO);
    let output = step(&mut relay, SECOND, Input::Bytes(&hello));
    (relay, stand_in.open(&output.bytes), output.close)
}

/// AUTH-04, the Link layer: a relay refuses a hub monitor it remembers with
/// the reason its admission gives, a Close alone in answer to the hub
/// monitor's Hello, while another remembered hub monitor still links. A key
/// the relay does not remember still gets "not paired", and its admission
/// is never asked, so it learns nothing of the refusal.
#[test]
fn auth_04_a_remembered_key_is_refused_with_the_admissions_reason() {
    let reasons = [
        (RelayClose::OnHold, 5),
        (RelayClose::Busy, 6),
        (RelayClose::Replaced, 7),
        (RelayClose::Full, 10),
    ];
    let remembered = [key(0x55).public(), key(0x66).public()];
    for (reason, code) in reasons {
        let refusing = |remembered: &[_]| {
            let refused = key(0x55).public();
            relay_end(relay_key(), remembered)
                .admitting(move |hub, _| (*hub == refused).then_some(reason))
        };

        let (relay, units, closed) = answer_to(refusing(&remembered), 0x55);
        assert_eq!(units, [close_unit(code)], "{reason:?}");
        assert!(closed, "{reason:?}");
        assert_eq!(relay.link(), &Link::Ended(Ended::Left(reason)));

        let (relay, units, closed) = answer_to(refusing(&remembered), 0x66);
        assert!(!closed && units.len() == 1, "{reason:?}");
        assert!(matches!(relay.link(), Link::Established(peer) if peer.key == key(0x66).public()));

        let (_, units, _) = answer_to(refusing(&remembered[1..]), 0x55);
        assert_eq!(units, [close_unit(4)], "{reason:?}");
    }
}

/// U6, W3: a relay decides whether to admit a remembered hub monitor when
/// its Hello arrives, the moment the relay first treats it as linked, and
/// not at the handshake, which anyone who recorded one can replay. It asks
/// once, of that hub monitor's key and the monitor instance its Hello
/// states (spec #705, R5), and never for a key it does not remember.
#[test]
fn the_admission_is_asked_once_when_the_hello_arrives() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let refusal = Arc::new(Mutex::new(None));
    let admitting = |remembered: &[_]| {
        let (asked, refusal) = (Arc::clone(&asked), Arc::clone(&refusal));
        relay_end(relay_key(), remembered).admitting(move |hub, instance| {
            asked.lock().unwrap().push((*hub, instance));
            *refusal.lock().unwrap()
        })
    };

    let mut relay = admitting(&[key(0x55).public()]);
    let mut stand_in = StandIn::dial(&mut relay, [0x55; 32], relay_key().public());
    assert!(asked.lock().unwrap().is_empty(), "asked at the handshake");
    *refusal.lock().unwrap() = Some(RelayClose::Busy);
    let hello = stand_in.record(&wire::HELLO);
    let output = step(&mut relay, SECOND, Input::Bytes(&hello));
    assert_eq!(stand_in.open(&output.bytes), [close_unit(6)]);
    let instance = MonitorInstance::from_bytes(wire::INSTANCE);
    assert_eq!(*asked.lock().unwrap(), [(key(0x55).public(), instance)]);

    asked.lock().unwrap().clear();
    let (_, units, _) = answer_to(admitting(&[key(0x66).public()]), 0x55);
    assert_eq!(units, [close_unit(4)]);
    assert!(asked.lock().unwrap().is_empty(), "asked of an unknown key");
}

/// SEC-04: a stand-in relay that holds the wrong identity key receives the
/// opening request and the handshake initiation, neither of which holds the
/// hub monitor's static key in the clear, and cannot decrypt the
/// initiation. Whatever it answers is a failed dial: the hub monitor closes
/// and sends no record.
#[test]
fn sec_04_a_wrong_relay_learns_nothing_that_identifies_the_hub() {
    let wrong = [0x66; 32];
    let answers: [(&str, Vec<u8>); 3] = [
        (
            "a reply of its own",
            [&[0x00, 0x30][..], &[0xa5; 48]].concat(),
        ),
        (
            "a reply of another length",
            [&[0x00, 0x31][..], &[0xa5; 49]].concat(),
        ),
        ("a close", Vec::new()),
    ];
    for (answer, bytes) in answers {
        let mut hub = hub_end(hub_key(), relay_key().public());
        let request = step(&mut hub, Duration::ZERO, Input::Tick).bytes;
        let initiation = step(&mut hub, Duration::ZERO, Input::Bytes(&REPLY)).bytes;
        let sent = [request.clone(), initiation.clone()].concat();
        assert_eq!(request, REQUEST, "{answer}");
        assert_eq!(initiation.len(), INITIATION, "{answer}");
        let hub_public = hub_key().public();
        assert!(
            !sent.windows(32).any(|w| w == hub_public.as_bytes()),
            "{answer}"
        );
        assert!(!StandIn::can_read(
            &initiation,
            wrong,
            &[&REQUEST[..], &REPLY].concat()
        ));

        let input = match bytes.is_empty() {
            true => Input::Closed,
            false => Input::Bytes(&bytes),
        };
        let output = step(&mut hub, SECOND, input);

        assert!(output.close && output.bytes.is_empty(), "{answer}");
        assert_eq!(hub.link(), &Link::Ended(Ended::Failed), "{answer}");
    }
}

/// The control: the right relay can read the same initiation.
#[test]
fn the_pinned_relay_can_read_the_initiation() {
    let mut hub = hub_end(hub_key(), relay_key().public());
    step(&mut hub, Duration::ZERO, Input::Tick);
    let initiation = step(&mut hub, Duration::ZERO, Input::Bytes(&REPLY)).bytes;

    assert!(StandIn::can_read(
        &initiation,
        [0x22; 32],
        &[&REQUEST[..], &REPLY].concat()
    ));
}

/// A hub monitor that hears nothing after its handshake initiation fails
/// the dial 30 seconds after dialling, naming that deadline until then.
#[test]
fn a_silent_relay_fails_the_dial_at_30_seconds() {
    let mut hub = hub_end(hub_key(), relay_key().public());
    step(&mut hub, 2 * SECOND, Input::Tick);
    let output = step(&mut hub, 3 * SECOND, Input::Bytes(&REPLY));
    assert_eq!(output.deadline, Some(Time::since_start(32 * SECOND)));

    let output = step(&mut hub, 32 * SECOND - NANOSECOND, Input::Tick);
    assert_eq!(output.deadline, Some(Time::since_start(32 * SECOND)));
    assert!(!output.close);
    let output = step(&mut hub, 32 * SECOND, Input::Tick);
    assert!(output.close && output.bytes.is_empty());
    assert_eq!(hub.link(), &Link::Ended(Ended::Failed));
}

/// A hub monitor whose handshake is done still needs the relay's Hello or
/// Close by the same deadline, and a relay the hub monitor's Hello.
#[test]
fn the_hellos_are_due_30_seconds_after_the_connection_began() {
    let mut relay = relay_end(relay_key(), &[hub_key().public()]);
    let stand_in = StandIn::dial(&mut relay, [0x11; 32], relay_key().public());
    assert_eq!(
        stand_in.first.deadline,
        Some(Time::since_start(30 * SECOND))
    );
    let late = step(&mut relay, 30 * SECOND + NANOSECOND, Input::Tick);
    assert!(late.close && late.bytes.is_empty());

    let mut hub = hub_end(hub_key(), relay_key().public());
    let stand_in = StandIn::answer(&mut hub, [0x22; 32]);
    assert_eq!(
        stand_in.first.deadline,
        Some(Time::since_start(30 * SECOND))
    );
    let output = step(&mut hub, 30 * SECOND, Input::Tick);
    assert!(output.close && output.bytes.is_empty());
    assert_eq!(hub.link(), &Link::Ended(Ended::Failed));
}

/// SEC-05 (V19): an on-path forger answers a hub monitor's dial with an
/// opening refusal the relay never sent, here "no shared revision" naming
/// revision 2 only. The refusal is unauthenticated, so the hub monitor
/// believes it: that dial ends incompatible, with nothing sent after the
/// request. It costs that dial and nothing else: the same pairing's next
/// dial, unforged, links, because every connection negotiates afresh.
#[test]
fn sec_05_a_forged_refusal_costs_one_dial_and_nothing_else() {
    let forged = [
        0x02, 0x00, 0x00, 0x01, 0x00, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let (mut hub, _) = paired();
    assert_eq!(step(&mut hub, Duration::ZERO, Input::Tick).bytes, REQUEST);
    let output = step(&mut hub, SECOND, Input::Bytes(&forged));
    assert!(output.close && output.bytes.is_empty(), "{output:?}");
    assert!(
        matches!(hub.opening(), climon2_link::Opening::Incompatible { .. }),
        "{:?}",
        hub.opening()
    );
    assert!(matches!(hub.link(), Link::Pending | Link::Ended(_)));

    let next = linked();
    assert!(matches!(next.relay.end.link(), Link::Established(_)));
}
