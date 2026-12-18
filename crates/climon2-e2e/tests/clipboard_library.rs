//! Library layer and Fault (`clipboard-v1`, #476, ADR 0023): a session's
//! clipboard copy through the installed client library's frozen C ABI, its
//! notices, the pull and the pulled bytes, against the host's fake daemon
//! peer, which sends what a real daemon never would. Expected
//! values come from the native header and the daemon wire reference's
//! Clipboard page, never from another run of the library.

#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use support::{Package, control::labelled, library::CHARGE, passive::*};

const CLIPBOARD: u64 = 15;
const COPIED: u64 = 1;
const COPY_TOO_LARGE: u64 = 2;
const COPY_CHUNK: u64 = 3;
const COPY_END: u64 = 4;
const COPY_HELD: u64 = 5;
const CLIPBOARD_RESULT: u64 = 14;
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

/// A wire Clipboard chunk of `count` bytes `x`, too long to spell in an
/// argument.
fn filled(count: u64) -> Value {
    json!({ "send": { "type": 0x4e, "hex": "03", "fill": [b'x', count] } })
}

/// A wire notice of `kind` naming copy `number` of `size` bytes.
fn notice(kind: u8, number: u64, size: u64) -> Value {
    clipboard(&format!("{kind:02x}{number:016x}{size:016x}"))
}

/// The success of the latest Pull clipboard, naming `copy`: a copy's
/// number and size, or none held.
fn pulled(copy: Option<(u64, u64)>) -> Value {
    let copy = copy.map(|(number, size)| json!({ "number": number.to_string(), "size": size }));
    let result = json!({ "kind": "clipboard", "copy": copy });
    response("$pull_clipboard", "ok", result, Value::Null)
}

/// A fake daemon that opens selecting `selected`, sends `after`, and then
/// answers the Pull clipboards in turn with `pulls`.
fn peer(selected: &[&str], after: Vec<Value>, pulls: Vec<Vec<Value>>) -> Value {
    let mut open = vec![opened(selected)];
    open.extend(after);
    json!({
        "hello": { "json": { "capabilities": ADVERTISED } },
        "open": open,
        "pull_clipboard_each": pulls,
        "leave": [leave_answer("ok", false, Value::Null)],
    })
}

/// A `CM1_PULL_CLIPBOARD` request with public `id`: it has no arguments.
fn pull(id: u64) -> Value {
    json!({ "tag": "pull_clipboard", "request_id": id })
}

fn no_bytes() -> Value {
    json!({ "null": true, "length": 0 })
}

/// The native clipboard record's data: a notice of `kind` naming `number`
/// and `size`, which carries no bytes.
fn named(kind: u64, number: u64, size: u64) -> Value {
    json!({ "kind": kind, "reserved": 0, "number": number, "size": size, "bytes": no_bytes() })
}

/// The native clipboard record's data: a chunk of `bytes`.
fn chunk(bytes: Value) -> Value {
    json!({ "kind": COPY_CHUNK, "reserved": 0, "number": 0, "size": 0, "bytes": bytes })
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

/// #476 and ADR 0023 Library (exact native mapping): with `clipboard-v1`
/// selected, each wire Clipboard arrives as one `CM1_CLIPBOARD` record in
/// order. The copy held at opening is `CM1_COPY_HELD`, a new one
/// `CM1_COPIED`, each with its number and size and no bytes, and a write
/// too large `CM1_COPY_TOO_LARGE` with the session's limit as its size.
/// `CM1_PULL_CLIPBOARD` reaches the daemon as Pull clipboard, its `CM1_OK`
/// Response carries `CM1_CLIPBOARD_RESULT` naming the copy, and the bytes
/// follow as `CM1_COPY_CHUNK` records, exact and in order, bytes that are
/// not UTF-8 and a full 65,535-byte chunk included, closed by
/// `CM1_COPY_END`. A pull of a session with no copy is `CM1_OK` with a
/// result that names none. While queued, a chunk is charged its record and
/// its bytes.
#[test]
fn installed_library_maps_notices_and_a_pulled_copy_exactly() {
    let package = Package::new();
    let root = root(&package);
    let fake = peer(
        &COPYING,
        vec![
            initial(json!("t")),
            notice(5, 2, 3),
            notice(1, 3, 65_537),
            clipboard("020000000000100000"),
        ],
        vec![
            vec![
                pulled(Some((3, 65_537))),
                filled(65_535),
                clipboard("0300ff"),
                clipboard("04"),
            ],
            vec![pulled(None)],
        ],
    );
    let steps = json!([
        { "do": "create", "peer": fake },
        { "do": "submit", "request": open(1, &REQUIRED, &ASKED) },
        { "do": "run" },
        { "do": "drain", "until": { "tag": CLIPBOARD, "count": 3 } },
        { "do": "submit", "request": pull(2) },
        { "do": "await_snapshot", "gauge": "event_records", "value": 4, "as": "charged" },
        { "do": "drain", "until": { "tag": CLIPBOARD, "count": 3 } },
        { "do": "submit", "request": pull(3) },
        { "do": "drain", "until": { "tag": RESPONSE } },
        { "do": "shutdown" },
        { "do": "finish" },
    ]);
    let report = script(&package, &root, steps.clone());
    let records = step(&report, 3)["records"].as_array().unwrap();
    assert_eq!(assert_response(&records[0], 1, 1, OK)["result_tag"], OPENED);
    assert_header(&records[1], INITIAL_METADATA, 1);
    let notices = [
        named(COPY_HELD, 2, 3),
        named(COPIED, 3, 65_537),
        named(COPY_TOO_LARGE, 0, 1_048_576),
    ];
    assert_eq!(copies(&records[2..]), notices);

    let charges = &labelled(&report, steps.as_array().unwrap(), "charged")["output"];
    // The response, two chunks and the end, and the chunks' bytes.
    assert_eq!(charges["event_bytes"], 4 * CHARGE + 65_537, "{charges:#}");
    let records = step(&report, 6)["records"].as_array().unwrap();
    let answer = assert_response(&records[0], 1, 2, OK);
    assert_eq!(answer["result_tag"], CLIPBOARD_RESULT);
    let result =
        json!({ "held": 1, "reserved": [0, 0, 0, 0, 0, 0, 0], "number": 3, "size": 65_537 });
    assert_eq!(answer["result"], result);
    let bytes = [
        chunk(json!("78".repeat(65_535))),
        chunk(json!("00ff")),
        named(COPY_END, 0, 0),
    ];
    assert_eq!(copies(&records[1..]), bytes);

    let records = step(&report, 8)["records"].as_array().unwrap();
    let answer = assert_response(&records[0], 1, 3, OK);
    assert_eq!(answer["result_tag"], CLIPBOARD_RESULT);
    let none = json!({ "held": 0, "reserved": [0, 0, 0, 0, 0, 0, 0], "number": 0, "size": 0 });
    assert_eq!(answer["result"], none);
    let received = report["peers"]["a"]["frames"].as_array().unwrap();
    let pulls: Vec<_> = received
        .iter()
        .filter(|frame| frame["type"] == 0x3c)
        .collect();
    assert_eq!(pulls.len(), 2, "{received:#?}");
    let (_, terminal) = finished(step(&report, 10));
    assert_left(terminal, 1);
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// #1267 and ADR 0023 Library: a pulled copy's bytes never raise a limit.
/// With `chunk_bytes` of 4,096, a wire chunk of 10,000 bytes is delivered
/// as records of at most 4,096 bytes, in order and exact, and the
/// connection goes on.
#[test]
fn installed_library_cuts_a_pulled_copys_bytes_to_the_chunk_limit() {
    let package = Package::new();
    let fake = peer(
        &COPYING,
        vec![initial(json!("t")), notice(1, 1, 10_002)],
        vec![vec![
            pulled(Some((1, 10_002))),
            filled(10_000),
            clipboard("0300ff"),
            clipboard("04"),
        ]],
    );
    let limits = json!({ "chunk_bytes": 4096 });
    let steps = json!([
        { "do": "create", "peer": fake, "startup": { "limits": limits } },
        { "do": "submit", "request": open(1, &REQUIRED, &ASKED) },
        { "do": "run" },
        { "do": "drain", "until": { "tag": CLIPBOARD, "count": 1 } },
        { "do": "submit", "request": pull(2) },
        { "do": "drain", "until": { "tag": CLIPBOARD, "count": 5 } },
        { "do": "shutdown" },
        { "do": "finish" },
    ]);
    let report = script(&package, &root(&package), steps);
    let records = step(&report, 5)["records"].as_array().unwrap();
    let expected = [
        chunk(json!("78".repeat(4096))),
        chunk(json!("78".repeat(4096))),
        chunk(json!("78".repeat(1808))),
        chunk(json!("00ff")),
        named(COPY_END, 0, 0),
    ];
    assert_eq!(copies(records), expected);
    let (_, terminal) = finished(step(&report, 7));
    assert_left(terminal, 1);
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// #476 and ADR 0023 Fault: a Clipboard on a connection that did not
/// select `clipboard-v1`, one before the Initial metadata, an empty body,
/// an unknown kind, a notice with a zero or with bytes after it, an empty
/// chunk, an end with bytes, and a chunk or an end that answers no pull
/// are each `invalid_record`. Each fails the connection with a diagnostic
/// and failed terminal evidence with passive retry, and no clipboard
/// record is delivered.
#[test]
fn installed_library_fails_the_connection_on_clipboard_faults() {
    let package = Package::new();
    let root = root(&package);
    let ready = || initial(json!("t"));
    let copied = || notice(1, 1, 5);
    let after = |fault: &str| peer(&COPYING, vec![ready(), clipboard(fault)], Vec::new());
    let cases = [
        (
            "unselected",
            peer(&SELECTED, vec![ready(), copied()], Vec::new()),
        ),
        ("early", peer(&COPYING, vec![copied()], Vec::new())),
        ("empty", after("")),
        ("unknown", after("0641")),
        ("zero number", after("0100000000000000000000000000000005")),
        ("zero size", after("0100000000000000010000000000000000")),
        ("short", after("010000000000000001")),
        ("trailing", after("01000000000000000100000000000000054c")),
        ("zero limit", after("020000000000000000")),
        ("no bytes", after("03")),
        ("unpulled chunk", after("0341")),
        ("unpulled end", after("04")),
        ("long end", after("0441")),
    ];
    let mut steps = Vec::new();
    for (name, fake) in &cases {
        steps.extend([
            json!({ "do": "create", "instance": name, "peer": fake }),
            json!({ "do": "submit", "instance": name, "request": open(1, &REQUIRED, &ASKED) }),
            json!({ "do": "run", "instance": name }),
            json!({ "do": "wait_run", "instance": name }),
            json!({ "do": "finish", "instance": name }),
        ]);
    }
    let report = script(&package, &root, json!(steps));
    let (origin, code) = (ORIGIN_TRANSPORT, "invalid_record");
    for (index, (name, _)) in cases.iter().enumerate() {
        let (records, terminal) = finished(step(&report, index * 5 + 4));
        assert_eq!(assert_response(&records[0], 1, 1, OK)["result_tag"], OPENED);
        assert_diagnostic(records.last().unwrap(), 1, origin, code);
        let broken = (CLIENT_FAILED, RETRY_PASSIVE, LEAVE_NOT_REQUIRED);
        assert_terminal(terminal, 1, broken, Some((origin, code)));
        assert!(copies(&records).is_empty(), "{name}: {records:#?}");
    }
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// ADR 0023 Fault: a pulled copy's bytes must be exactly the size its
/// answer named. More bytes than that, and an end before all of them, each
/// fail the connection as `invalid_record`, after the bytes that were in
/// bounds.
#[test]
fn installed_library_fails_the_connection_when_a_pull_breaks_its_stated_size() {
    let package = Package::new();
    let root = root(&package);
    let pulling = |bytes: Vec<Value>| {
        let mut answer = vec![pulled(Some((1, 5)))];
        answer.extend(bytes);
        peer(
            &COPYING,
            vec![initial(json!("t")), notice(1, 1, 5)],
            vec![answer],
        )
    };
    let cases = [
        (
            "overrun",
            pulling(vec![clipboard("0348656c6c6f"), clipboard("0321")]),
            1,
        ),
        (
            "short",
            pulling(vec![clipboard("0348656c6c"), clipboard("04")]),
            1,
        ),
        ("oversized", pulling(vec![clipboard("0348656c6c6f21")]), 0),
    ];
    let mut steps = Vec::new();
    for (name, fake, _) in &cases {
        steps.extend([
            json!({ "do": "create", "instance": name, "peer": fake }),
            json!({ "do": "submit", "instance": name, "request": open(1, &REQUIRED, &ASKED) }),
            json!({ "do": "run", "instance": name }),
            json!({ "do": "drain", "instance": name, "until": { "tag": CLIPBOARD, "count": 1 } }),
            json!({ "do": "submit", "instance": name, "request": pull(2) }),
            json!({ "do": "wait_run", "instance": name }),
            json!({ "do": "finish", "instance": name }),
        ]);
    }
    let report = script(&package, &root, json!(steps));
    let (origin, code) = (ORIGIN_TRANSPORT, "invalid_record");
    for (index, (name, _, chunks)) in cases.iter().enumerate() {
        let (records, terminal) = finished(step(&report, index * 7 + 6));
        assert_diagnostic(records.last().unwrap(), 1, origin, code);
        let broken = (CLIENT_FAILED, RETRY_PASSIVE, LEAVE_NOT_REQUIRED);
        assert_terminal(terminal, 1, broken, Some((origin, code)));
        assert_eq!(copies(&records).len(), *chunks, "{name}: {records:#?}");
    }
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// ADR 0023 Library: the rule that asked for `clipboard-v1` only where one
/// delivery could hold the largest copy is gone, because a copy no longer
/// arrives by value. An Open asking for it as optional offers it to the
/// daemon with the default `drain_payload_bytes` of 65,536 and with one
/// byte less, which once withheld it.
#[test]
fn installed_library_offers_the_clipboard_family_whatever_a_delivery_holds() {
    let package = Package::new();
    let root = root(&package);
    let small = json!({ "limits": { "drain_payload_bytes": 65_535, "chunk_bytes": 4096 } });
    let mut steps = Vec::new();
    for (name, startup) in [("roomy", json!({})), ("small", small)] {
        let fake = peer(&SELECTED, vec![initial(json!("t"))], Vec::new());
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
    for name in ["roomy", "small"] {
        let frames = &report["peers"][name]["frames"];
        assert_eq!(
            frames[1]["body"]["optional_capabilities"],
            json!(ASKED),
            "{name}: {frames:#}"
        );
    }
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}
