//! #792 (spec #705 as amended on 2026-12-08; resolutions #780 and #769): a
//! running hub monitor's status file, as the crate README describes it. Its
//! header gives the monitor's process ID and instance ID whatever the
//! file's version; each relay's entry is its link thread's last report,
//! typed, with no label and no store fact. An unknown cause reads as
//! unknown, and extra fields are tolerated.

use climon2_core::{
    monitor_status::{self, Behind, Cause, Header, Read, RelayReport, Report, Retry, Status},
    pairing::PublicKey,
};
use std::io;

const INSTANCE: &str = "8f3a510c0123456789abcdef01234567";

fn key(byte: u8) -> PublicKey {
    PublicKey::new([byte; 32])
}

fn hex(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn header() -> Header {
    Header {
        process: 4242,
        instance: INSTANCE.to_owned(),
    }
}

fn report(byte: u8, report: Report) -> RelayReport {
    RelayReport {
        relay_public_key: key(byte),
        report,
    }
}

/// Every kind of report, one relay each.
fn every_report() -> Status {
    Status {
        header: header(),
        relays: vec![
            report(1, Report::Idle),
            report(2, Report::Dialling),
            report(
                3,
                Report::Linked {
                    release: "1.2.3".to_owned(),
                },
            ),
            report(
                4,
                Report::Down {
                    cause: Cause::LinkLost,
                    retry: Retry::Backoff,
                    behind: None,
                },
            ),
            report(
                5,
                Report::Down {
                    cause: Cause::Incompatible,
                    retry: Retry::Slow,
                    behind: Some(Behind::Monitor),
                },
            ),
        ],
    }
}

/// The file [`every_report`] is, written by hand from the README.
fn every_report_text() -> String {
    format!(
        concat!(
            r#"{{"version":1,"process":4242,"instance":"{instance}","relays":["#,
            r#"{{"relay_public_key":"{k1}","link":"idle"}},"#,
            r#"{{"relay_public_key":"{k2}","link":"dialling"}},"#,
            r#"{{"relay_public_key":"{k3}","link":"linked","release":"1.2.3"}},"#,
            r#"{{"relay_public_key":"{k4}","link":"down","cause":"link_lost","retry":"backoff"}},"#,
            r#"{{"relay_public_key":"{k5}","link":"down","cause":"incompatible","retry":"slow","behind":"monitor"}}"#,
            "]}}\n"
        ),
        instance = INSTANCE,
        k1 = hex(1),
        k2 = hex(2),
        k3 = hex(3),
        k4 = hex(4),
        k5 = hex(5),
    )
}

/// #792: a status file is one line of version 1 JSON with its header and
/// each relay's report, and reads back as written.
#[test]
fn a_status_file_holds_its_header_and_each_relays_report() {
    let status = every_report();
    let written = monitor_status::encode(&status);
    assert_eq!(
        String::from_utf8(written.clone()).unwrap(),
        every_report_text()
    );
    assert_eq!(
        monitor_status::decode(&written).unwrap(),
        Read::Current(status)
    );
}

/// #780, item 1: every cause is written by its own code and read back.
#[test]
fn every_cause_has_its_own_code() {
    let causes = [
        (Cause::LinkLost, "link_lost"),
        (Cause::RelayStopping, "relay_stopping"),
        (Cause::RelayRestarting, "relay_restarting"),
        (Cause::Cut, "cut"),
        (Cause::NotPaired, "not_paired"),
        (Cause::OnHold, "on_hold"),
        (Cause::Busy, "busy"),
        (Cause::Replaced, "replaced"),
        (Cause::ProtocolViolation, "protocol_violation"),
        (Cause::RelayFull, "relay_full"),
        (Cause::Incompatible, "incompatible"),
        (Cause::Disconnected, "disconnected"),
        (Cause::Forgotten, "forgotten"),
        (Cause::Stopped, "stopped"),
    ];
    for retry in [
        (Retry::Backoff, "backoff"),
        (Retry::Slow, "slow"),
        (Retry::Never, "never"),
    ] {
        for (cause, code) in causes {
            let status = Status {
                header: header(),
                relays: vec![report(
                    1,
                    Report::Down {
                        cause,
                        retry: retry.0,
                        behind: Some(Behind::Relay),
                    },
                )],
            };
            let written = String::from_utf8(monitor_status::encode(&status)).unwrap();
            let entry = format!(
                r#""link":"down","cause":"{code}","retry":"{}","behind":"relay"}}"#,
                retry.1
            );
            assert!(written.contains(&entry), "{written}");
            let read = monitor_status::decode(written.as_bytes()).unwrap();
            assert_eq!(read, Read::Current(status));
        }
    }
}

/// #769: a cause this release does not know reads as unknown, and fields
/// it does not know are tolerated, in the header and in a relay's entry.
#[test]
fn an_unknown_cause_reads_as_unknown_and_extra_fields_are_tolerated() {
    let text = format!(
        concat!(
            r#"{{"version":1,"process":7,"instance":"{instance}","host":"x","relays":["#,
            r#"{{"relay_public_key":"{k1}","link":"down","cause":"solar_flare","retry":"never","seen":3}}"#,
            "]}}"
        ),
        instance = INSTANCE,
        k1 = hex(1),
    );
    let read = monitor_status::decode(text.as_bytes()).unwrap();
    let expected = Status {
        header: Header {
            process: 7,
            instance: INSTANCE.to_owned(),
        },
        relays: vec![report(
            1,
            Report::Down {
                cause: Cause::Unknown,
                retry: Retry::Never,
                behind: None,
            },
        )],
    };
    assert_eq!(read, Read::Current(expected));
}

/// #780, item 1: the header reads whatever the file's version; the rest
/// of a file of another version is not read.
#[test]
fn the_header_of_another_version_is_read() {
    let text = format!(
        r#"{{"version":2,"process":4242,"instance":"{INSTANCE}","relays":"not as version 1 has them"}}"#
    );
    let read = monitor_status::decode(text.as_bytes()).unwrap();
    assert_eq!(read, Read::Other(header()));
}

/// A file that is not a whole status file is damage, an `InvalidData`
/// error that says where, whatever its version.
#[test]
fn a_damaged_status_file_is_an_error() {
    let good = every_report_text();
    let damaged = [
        "{broken".to_owned(),
        "[]".to_owned(),
        r#"{"version":1,"relays":[]}"#.to_owned(),
        good.replace("\"process\":4242", "\"process\":\"4242\""),
        good.replace(r#""link":"idle""#, r#""link":"asleep""#),
        good.replace(r#","retry":"backoff""#, ""),
        good.replace(&hex(2), "not a key"),
        r#"{"version":2,"process":1}"#.to_owned(),
    ];
    for text in damaged {
        let error = monitor_status::decode(text.as_bytes()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{text}");
        let said = error.to_string();
        assert!(said.starts_with("damaged status file: "), "{said}");
    }
}

/// A file of version 1 must have its relays, unlike one of another
/// version.
#[test]
fn a_version_1_file_must_have_its_relays() {
    let text = format!(r#"{{"version":1,"process":1,"instance":"{INSTANCE}"}}"#);
    let error = monitor_status::decode(text.as_bytes()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    let other = format!(r#"{{"version":3,"process":1,"instance":"{INSTANCE}"}}"#);
    assert!(matches!(
        monitor_status::decode(other.as_bytes()).unwrap(),
        Read::Other(_)
    ));
}

/// #780, item 3: a monitor's files in the status folder are named by its
/// instance ID: `<name>.json`, `<name>.lock`, and a write cut short,
/// `.<name>.json.<random>.tmp`. Each file's name gives its monitor's.
#[test]
fn a_monitors_files_are_named_by_its_instance() {
    assert_eq!(
        monitor_status::status_file(INSTANCE),
        format!("{INSTANCE}.json")
    );
    assert_eq!(
        monitor_status::lock_file(INSTANCE),
        format!("{INSTANCE}.lock")
    );
    for file in [
        format!("{INSTANCE}.json"),
        format!("{INSTANCE}.lock"),
        format!(".{INSTANCE}.json.0011.tmp"),
        INSTANCE.to_owned(),
    ] {
        assert_eq!(monitor_status::owner(&file), INSTANCE, "{file}");
    }
}
