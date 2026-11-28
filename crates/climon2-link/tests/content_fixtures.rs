//! Content fixtures at the Link layer (#518; STR-03, ONE-04): every record a
//! content fixture holds is a record the link code reads and writes byte
//! for byte, and crosses a link in units of at most 16,384 bytes, each one
//! fragment of one record. This file runs in every platform's test job.

mod content;
mod samples;
mod support;
mod wire;

use climon2_link::{Advertisement, HubRecord, Input, RelayRecord, RelayStream};
use content::Entry;
use samples::{
    LATER, advertise, from_hub, from_relay, open_stream, open_stream_record, session,
    session_record, stream_opened, stream_opened_record,
};

/// A record's plaintext is the stream it crosses on and its bytes, tag
/// included, as the record pages give them; those bytes read back as the
/// record, and nothing else does.
#[test]
fn a_record_is_its_plaintext_on_its_stream() {
    let advertised = advertise(climon2_link::Advertisement::Session(session()));
    assert_eq!(advertised.plaintext(), (0, session_record()));
    let opened = from_relay(4, stream_opened());
    assert_eq!(opened.plaintext(), (4, stream_opened_record()));
    assert_eq!(
        RelayRecord::from_plaintext(0, &session_record()),
        Some(advertised)
    );
    assert_eq!(
        RelayRecord::from_plaintext(4, &stream_opened_record()),
        Some(opened)
    );
    assert_eq!(
        RelayRecord::from_plaintext(0, &stream_opened_record()),
        None
    );
    assert_eq!(RelayRecord::from_plaintext(4, &[0xff]), None);

    let open = from_hub(7, open_stream());
    assert_eq!(open.plaintext(), (7, open_stream_record()));
    assert_eq!(
        HubRecord::from_plaintext(7, &open_stream_record()),
        Some(open)
    );
    assert_eq!(HubRecord::from_plaintext(0, &open_stream_record()), None);
    assert_eq!(HubRecord::from_plaintext(7, &[0x20]), None);
}

/// Every platform recorded so far holds a recording of every script and
/// nothing else; GNU/Linux is among them.
#[test]
fn every_platform_records_every_script() {
    let platforms = content::platforms();
    assert!(
        platforms.iter().any(|platform| platform == "linux"),
        "{platforms:?}"
    );
    let mut scripts: Vec<String> = content::SCRIPTS.iter().map(|s| (*s).to_owned()).collect();
    scripts.sort();
    for platform in platforms {
        assert_eq!(content::scripts(&platform), scripts, "{platform}");
    }
}

/// Each fixture's records read back as the records they are, byte for
/// byte; each event is followed at once by the Event record it became; and
/// the session it records is advertised, opened and ended on its stream.
#[test]
fn every_fixture_holds_records_the_link_code_reads_and_writes() {
    for fixture in content::recorded() {
        let name = fixture.name();
        let entries = &fixture.entries;
        for (at, entry) in entries.iter().enumerate() {
            match entry {
                Entry::Hub(stream, bytes) => {
                    let record = HubRecord::from_plaintext(*stream, bytes);
                    let record = record.unwrap_or_else(|| panic!("{name}: entry {at}"));
                    assert_eq!(record.plaintext(), (*stream, bytes.clone()), "{name}");
                }
                Entry::Relay(stream, bytes) => {
                    let record = RelayRecord::from_plaintext(*stream, bytes);
                    let record = record.unwrap_or_else(|| panic!("{name}: entry {at}"));
                    assert_eq!(record.plaintext(), (*stream, bytes.clone()), "{name}");
                }
                Entry::Event(stream, _) => {
                    let Some(Entry::Relay(on, bytes)) = entries.get(at + 1) else {
                        panic!("{name}: event {at} became no record");
                    };
                    assert_eq!(on, stream, "{name}: event {at}");
                    assert!(
                        matches!(
                            RelayRecord::from_plaintext(*on, bytes),
                            Some(RelayRecord::Stream {
                                record: RelayStream::Event(_),
                                ..
                            })
                        ),
                        "{name}: event {at}"
                    );
                }
            }
        }
        let relayed = relay_records(entries);
        assert!(
            matches!(
                relayed.first(),
                Some(RelayRecord::Advertisement(Advertisement::Session(_)))
            ),
            "{name}: the session is advertised first"
        );
        assert!(
            matches!(
                relayed.last(),
                Some(RelayRecord::Stream {
                    record: RelayStream::Ended(_),
                    ..
                })
            ),
            "{name}: the stream ends last"
        );
    }
}

/// ONE-04 and STR-03: replayed to each end, every fixture crosses a link
/// exactly. A relay given the recorded hub monitor's records sends the
/// recorded records, every unit at most 16,384 bytes and one fragment of
/// one record; a hub monitor given the recorded relay's records takes them
/// as they were recorded, and sends the recorded hub monitor's records.
#[test]
fn every_fixture_replays_to_both_ends_of_a_link() {
    for fixture in content::recorded() {
        let name = fixture.name();
        let (mut relay, mut hub_stand_in) = samples::linked_relay();
        let (mut hub, mut relay_stand_in) = samples::linked_hub();
        let mut sent_by_relay = Vec::new();
        let mut taken_by_hub = Vec::new();
        for entry in &fixture.entries {
            match entry {
                Entry::Hub(stream, bytes) => {
                    let record = HubRecord::from_plaintext(*stream, bytes).unwrap();
                    hub.send(&record).expect("the hub monitor sends it");
                    let output = wire::step(&mut hub, LATER, Input::Tick);
                    assert_eq!(
                        reassembled(&mut relay_stand_in, &output.bytes),
                        [(*stream, bytes.clone())],
                        "{name}"
                    );
                    let unit = hub_stand_in.fragmented(*stream, bytes);
                    let output = wire::step(&mut relay, LATER, Input::Bytes(&unit));
                    assert!(!output.close, "{name}");
                    assert_eq!(relay.records(), [record], "{name}");
                }
                Entry::Relay(stream, bytes) => {
                    let record = RelayRecord::from_plaintext(*stream, bytes).unwrap();
                    relay.send(&record).expect("the relay sends it");
                    let output = wire::step(&mut relay, LATER, Input::Tick);
                    sent_by_relay.extend(reassembled(&mut hub_stand_in, &output.bytes));
                    let units = relay_stand_in.fragmented(*stream, bytes);
                    let output = wire::step(&mut hub, LATER, Input::Bytes(&units));
                    assert!(!output.close, "{name}");
                    taken_by_hub.extend(hub.records());
                }
                Entry::Event(..) => {}
            }
        }
        let recorded: Vec<_> = relay_records(&fixture.entries);
        let plaintexts: Vec<_> = recorded.iter().map(RelayRecord::plaintext).collect();
        assert_eq!(sent_by_relay, plaintexts, "{name}");
        assert_eq!(taken_by_hub, recorded, "{name}");
    }
}

/// The records a fixture's relay sent, in order.
fn relay_records(entries: &[Entry]) -> Vec<RelayRecord> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Relay(stream, bytes) => RelayRecord::from_plaintext(*stream, bytes),
            _ => None,
        })
        .collect()
}

/// The records the units in `bytes` carry, each on its stream, from their
/// fragments; every unit is at most 16,384 bytes.
fn reassembled(stand_in: &mut wire::StandIn, bytes: &[u8]) -> Vec<(u32, Vec<u8>)> {
    let units = wire::units(bytes);
    assert!(units.iter().all(|unit| unit.len() - 2 <= 16_384));
    let mut records = Vec::new();
    let mut partial: Vec<(u32, Vec<u8>)> = Vec::new();
    for plaintext in stand_in.open(bytes) {
        let stream = u32::from_be_bytes(plaintext[..4].try_into().unwrap());
        let more = plaintext[4] == 1;
        let fragment = &plaintext[5..];
        if stream == 0 && fragment.is_empty() {
            continue;
        }
        let at = partial.iter().position(|(on, _)| *on == stream);
        let mut record = at.map(|at| partial.remove(at).1).unwrap_or_default();
        record.extend(fragment);
        if more {
            partial.push((stream, record));
        } else {
            records.push((stream, record));
        }
    }
    assert!(partial.is_empty(), "a record left unfinished");
    records
}
