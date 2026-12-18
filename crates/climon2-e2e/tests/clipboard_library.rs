//! Library layer and Fault (`clipboard-v1`, #476): clipboard copies
//! through the installed client library's frozen C ABI, against the host's
//! fake daemon peer, which sends what a real daemon never would. Expected
//! values come from the native header and the daemon wire reference's
//! Clipboard page, never from another run of the library.

#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use support::{Package, control::labelled, library::CHARGE, passive::*};

const CLIPBOARD: u64 = 15;
const COPIED: u64 = 1;
const COPY_TOO_LARGE: u64 = 2;
/// What the fake daemon advertises: its title and clipboard families.
const ADVERTISED: [&str; 8] = [
    "attach",
    "kill",
    "state-v1",
    "client-startup-v1",
    "daemon-wire-v1",
    "monitor-v1",
    "title-v1",
    "clipboard-v1",
];
/// What the fake daemon selects when the Open asks for copies.
const COPYING: [&str; 4] = ["daemon-wire-v1", "monitor-v1", "title-v1", "clipboard-v1"];
const ASKED: [&str; 2] = ["title-v1", "clipboard-v1"];

/// A wire Clipboard `0x4e` whose body is `hex`.
fn clipboard(hex: &str) -> Value {
    json!({ "send": { "type": 0x4e, "hex": hex } })
}

/// A wire copy of `count` bytes `x`, too long to spell in an argument.
fn filled(count: u64) -> Value {
    json!({ "send": { "type": 0x4e, "hex": "01", "fill": [b'x', count] } })
}

/// A fake daemon that opens selecting `selected` and then sends `after`.
fn peer(selected: &[&str], after: Vec<Value>) -> Value {
    let mut open = vec![opened(selected)];
    open.extend(after);
    json!({
        "hello": { "json": { "capabilities": ADVERTISED } },
        "open": open,
        "leave": [leave_answer("ok", false, Value::Null)],
    })
}

/// The native clipboard record's data: `kind` and `bytes`.
fn native(kind: u64, bytes: Value) -> Value {
    json!({ "kind": kind, "reserved": 0, "bytes": bytes })
}

/// The clipboard records among `records`, each as its data, after checking
/// their generation.
fn copies(records: &[Value]) -> Vec<Value> {
    records
        .iter()
        .filter(|record| record["tag"] == CLIPBOARD)
        .map(|record| {
            assert_header(record, CLIPBOARD, 1);
            record["clipboard"].clone()
        })
        .collect()
}

/// #476 Library (exact native mapping): with `clipboard-v1` selected, each
/// wire Clipboard arrives as one `CM1_CLIPBOARD` record in order: a copy
/// as `CM1_COPIED` with its exact bytes, bytes that are not UTF-8 and the
/// largest, 65,536-byte copy included, and too large as
/// `CM1_COPY_TOO_LARGE` with no bytes. While queued, each is charged its
/// record and its bytes.
#[test]
fn installed_library_maps_clipboard_copies_exactly() {
    let package = Package::new();
    let root = root(&package);
    let largest = "78".repeat(65_536);
    let fake = peer(
        &COPYING,
        vec![
            initial(json!("t")),
            clipboard("0148656c6c6f"),
            clipboard("0100ff"),
            clipboard("02"),
            filled(65_536),
        ],
    );
    let steps = json!([
        { "do": "create", "peer": fake },
        { "do": "submit", "request": open(1, &REQUIRED, &ASKED) },
        { "do": "run" },
        { "do": "await_snapshot", "gauge": "event_records", "value": 6, "as": "charged" },
        { "do": "drain", "until": { "tag": CLIPBOARD, "count": 4 } },
        { "do": "shutdown" },
        { "do": "finish" },
    ]);
    let report = script(&package, &root, steps.clone());
    let charges = &labelled(&report, steps.as_array().unwrap(), "charged")["output"];
    let selected = TOKEN * COPYING.len() as u64;
    // The title "t", then each copy's bytes.
    let payload = 1 + 5 + 2 + 65_536;
    assert_eq!(
        charges["event_bytes"],
        6 * CHARGE + selected + payload,
        "{charges:#}"
    );
    let records = step(&report, 4)["records"].as_array().unwrap();
    assert_eq!(assert_response(&records[0], 1, 1, OK)["result_tag"], OPENED);
    assert_header(&records[1], INITIAL_METADATA, 1);
    let expected = [
        native(COPIED, json!("48656c6c6f")),
        native(COPIED, json!("00ff")),
        native(COPY_TOO_LARGE, json!({ "null": true, "length": 0 })),
        native(COPIED, json!(largest)),
    ];
    assert_eq!(copies(&records[2..]), expected);
    let (_, terminal) = finished(step(&report, 6));
    assert_left(terminal, 1);
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// #1267 Library: at limits `config.toml` accepts that leave 65,536 bytes of
/// the event allowance outside the progress reserve, a copy of up to 65,232
/// bytes fits beside the 304 a record costs and arrives exactly; one byte
/// more never could, so it arrives as too large, and the connection goes on.
#[test]
fn installed_library_reports_a_copy_the_event_allowance_cannot_hold_as_too_large() {
    let package = Package::new();
    let fake = peer(
        &COPYING,
        vec![
            initial(json!("t")),
            filled(65_232),
            filled(65_233),
            clipboard("0100ff"),
        ],
    );
    let limits = json!({ "event_bytes": 131_072, "progress_bytes": 65_536 });
    let steps = json!([
        { "do": "create", "peer": fake, "startup": { "limits": limits } },
        { "do": "submit", "request": open(1, &REQUIRED, &ASKED) },
        { "do": "run" },
        { "do": "drain", "until": { "tag": CLIPBOARD, "count": 3 } },
        { "do": "shutdown" },
        { "do": "finish" },
    ]);
    let report = script(&package, &root(&package), steps);
    let records = step(&report, 3)["records"].as_array().unwrap();
    let expected = [
        native(COPIED, json!("78".repeat(65_232))),
        native(COPY_TOO_LARGE, json!({ "null": true, "length": 0 })),
        native(COPIED, json!("00ff")),
    ];
    assert_eq!(copies(records), expected);
    let (_, terminal) = finished(step(&report, 5));
    assert_left(terminal, 1);
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// #476 Fault: a Clipboard on a connection that did not select
/// `clipboard-v1`, one before the Initial metadata, an empty copy, an
/// unknown kind and too large with bytes are each `invalid_record`; a copy
/// past 65,536 bytes, which no delivery of the default
/// `drain_payload_bytes` holds, is `resource_limit`. Each fails the
/// connection with a diagnostic and failed terminal evidence with passive
/// retry, and no copy is delivered.
#[test]
fn installed_library_fails_the_connection_on_clipboard_faults() {
    let package = Package::new();
    let root = root(&package);
    let ready = || initial(json!("t"));
    let invalid = (ORIGIN_TRANSPORT, "invalid_record");
    let library = (ORIGIN_LIBRARY, "resource_limit");
    let cases = [
        (
            "unselected",
            peer(&SELECTED, vec![ready(), clipboard("0141")]),
            invalid,
        ),
        ("early", peer(&COPYING, vec![clipboard("0141")]), invalid),
        (
            "empty",
            peer(&COPYING, vec![ready(), clipboard("01")]),
            invalid,
        ),
        (
            "oversized",
            peer(&COPYING, vec![ready(), filled(65_537)]),
            library,
        ),
        (
            "unknown",
            peer(&COPYING, vec![ready(), clipboard("0341")]),
            invalid,
        ),
        (
            "trailing",
            peer(&COPYING, vec![ready(), clipboard("0241")]),
            invalid,
        ),
    ];
    let mut steps = Vec::new();
    for (name, fake, _) in &cases {
        steps.extend([
            json!({ "do": "create", "instance": name, "peer": fake }),
            json!({ "do": "submit", "instance": name, "request": open(1, &REQUIRED, &ASKED) }),
            json!({ "do": "run", "instance": name }),
            json!({ "do": "wait_run", "instance": name }),
            json!({ "do": "finish", "instance": name }),
        ]);
    }
    let report = script(&package, &root, json!(steps));
    for (index, (name, _, (origin, code))) in cases.iter().enumerate() {
        let (records, terminal) = finished(step(&report, index * 5 + 4));
        assert_eq!(assert_response(&records[0], 1, 1, OK)["result_tag"], OPENED);
        assert_diagnostic(records.last().unwrap(), 1, *origin, code);
        let broken = (CLIENT_FAILED, RETRY_PASSIVE, LEAVE_NOT_REQUIRED);
        assert_terminal(terminal, 1, broken, Some((*origin, code)));
        assert!(copies(&records).is_empty(), "{name}: {records:#?}");
    }
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// #476 Library (copies only where a delivery holds one): an Open asking
/// for `clipboard-v1` as optional offers it to the daemon with the default
/// `drain_payload_bytes` of 65,536, and leaves it out with one byte less,
/// so no copy can arrive that no delivery could hold.
#[test]
fn installed_library_offers_copies_only_when_a_delivery_holds_one() {
    let package = Package::new();
    let root = root(&package);
    let small = json!({ "limits": { "drain_payload_bytes": 65_535, "chunk_bytes": 4096 } });
    let mut steps = Vec::new();
    for (name, startup) in [("roomy", json!({})), ("small", small)] {
        let fake = peer(&SELECTED, vec![initial(json!("t"))]);
        steps.extend([
            json!({ "do": "create", "instance": name, "peer": fake, "startup": startup }),
            json!({ "do": "submit", "instance": name, "request": open(1, &REQUIRED, &ASKED) }),
            json!({ "do": "run", "instance": name }),
            json!({ "do": "drain", "instance": name, "until": { "tag": INITIAL_METADATA } }),
            json!({ "do": "shutdown", "instance": name }),
            json!({ "do": "finish", "instance": name }),
        ]);
    }
    let report = script(&package, &root, json!(steps));
    for (name, offered) in [("roomy", &ASKED[..]), ("small", &ASKED[..1])] {
        let frames = &report["peers"][name]["frames"];
        assert_eq!(
            frames[1]["body"]["optional_capabilities"],
            json!(offered),
            "{name}: {frames:#}"
        );
    }
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}
