//! Library layer and Fault (`annotations-v1`, #607): a session's
//! annotations through the installed client library's frozen C ABI, against
//! the host's fake daemon peer, which sends what a real daemon never would,
//! and, for the two colours of #1210, against a real session daemon.
//! Expected values come from the native header and the Set annotations and
//! Annotations pages, never from another run of the library.

#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use support::{
    Package,
    control::{Session, assert_ok, labelled},
    library::CHARGE,
    passive::*,
};

const ANNOTATIONS_RESULT: u64 = 13;
const ANNOTATIONS: u64 = 16;
const NAME: u64 = 1;
const COLOR: u64 = 2;
const NOTE: u64 = 4;
const BLACK: u64 = 1;
const CYAN: u64 = 7;
const BRIGHT_BLACK: u64 = 9;
const BRIGHT_WHITE: u64 = 16;
/// What the fake daemon advertises: its title and annotations families.
const ADVERTISED: [&str; 8] = [
    "attach",
    "kill",
    "state-v1",
    "client-startup-v1",
    "daemon-wire-v1",
    "monitor-v1",
    "title-v1",
    "annotations-v1",
];
/// What the fake daemon selects when the Open asks for annotations.
const ANNOTATING: [&str; 4] = ["daemon-wire-v1", "monitor-v1", "title-v1", "annotations-v1"];
const ASKED: [&str; 2] = ["title-v1", "annotations-v1"];

/// A wire Annotations changed of `name`, `color` and `note`.
fn changed(name: Value, color: Value, note: Value) -> Value {
    send(0x4f, json!({ "name": name, "color": color, "note": note }))
}

fn unset() -> Value {
    changed(Value::Null, Value::Null, Value::Null)
}

/// The success of the latest Set annotations.
fn stored(changed: bool) -> Value {
    response(
        "$set_annotations",
        "ok",
        json!({ "kind": "annotations", "changed": changed }),
        Value::Null,
    )
}

/// A fake daemon that opens selecting `selected`, sends `after`, and then
/// answers the Set annotations in turn with `sets`.
fn peer(selected: &[&str], after: Vec<Value>, sets: Vec<Vec<Value>>) -> Value {
    let mut open = vec![opened(selected)];
    open.extend(after);
    json!({
        "hello": { "json": { "capabilities": ADVERTISED } },
        "open": open,
        "set_annotations_each": sets,
        "leave": [leave_answer("ok", false, Value::Null)],
    })
}

/// A `CM1_SET_ANNOTATIONS` request with public `id`.
fn set(id: u64, fields: u64, color: u64, name: Value, note: Value) -> Value {
    json!({ "tag": "set_annotations", "request_id": id, "fields": fields,
            "color": color, "name": name, "note": note })
}

/// Optional text's native form: absent, or present with its value.
fn text(value: Option<&str>) -> Value {
    match value {
        Some(value) => json!({ "present": 1, "reserved": 0, "value": value }),
        None => json!({ "present": 0, "reserved": 0, "value": { "null": true, "length": 0 } }),
    }
}

/// The native annotations record's data.
fn native(color: u64, name: Option<&str>, note: Option<&str>) -> Value {
    json!({ "color": color, "reserved": 0, "name": text(name), "note": text(note) })
}

/// The annotations records among `records`, each as its data, after
/// checking their generation.
fn annotations(records: &[Value]) -> Vec<Value> {
    records
        .iter()
        .filter(|record| record["tag"] == ANNOTATIONS)
        .map(|record| {
            assert_header(record, ANNOTATIONS, 1);
            record["annotations"].clone()
        })
        .collect()
}

/// The bodies of the Set annotations frames the fake daemon received, each
/// without its wire request ID.
fn sets_received(report: &Value) -> Vec<Value> {
    let frames = report["peers"]["a"]["frames"].as_array().unwrap();
    frames
        .iter()
        .filter(|frame| frame["type"] == 0x3b)
        .map(|frame| {
            let mut body = frame["body"].clone();
            body.as_object_mut().unwrap().remove("request_id");
            body
        })
        .collect()
}

/// #607 Library (exact native mapping and order): with `annotations-v1`
/// selected, the wire Annotations changed right after Initial metadata is
/// the `CM1_ANNOTATIONS` right after `CM1_INITIAL_METADATA`, all unset. A
/// Set of a name and a colour reaches the daemon as only those members,
/// its changed record precedes its `CM1_OK` Response with
/// `CM1_ANNOTATIONS_RESULT` and `changed` 1, and while queued that record is
/// charged its record and its text. A second Set clearing the name (null
/// and zero) and the colour (`CM1_COLOR_NONE`) and writing a note is sent
/// as two nulls and the note; answered `changed:false` with no record, it
/// is `changed` 0.
#[test]
fn installed_library_maps_annotations_exactly() {
    let package = Package::new();
    let root = root(&package);
    let note = "Deploys from main.\nAsk Sam.";
    let fake = peer(
        &ANNOTATING,
        vec![initial(json!("t")), unset()],
        vec![
            vec![
                changed(json!("api server"), json!("cyan"), Value::Null),
                stored(true),
            ],
            vec![stored(false)],
        ],
    );
    let steps = json!([
        { "do": "create", "peer": fake },
        { "do": "submit", "request": open(1, &REQUIRED, &ASKED) },
        { "do": "run" },
        { "do": "drain", "until": { "tag": ANNOTATIONS } },
        { "do": "submit", "request": set(2, NAME | COLOR, CYAN, json!("api server"), Value::Null) },
        { "do": "await_snapshot", "gauge": "event_records", "value": 2, "as": "charged" },
        { "do": "drain", "until": { "response": 2 } },
        { "do": "submit", "request": set(3, NAME | COLOR | NOTE, 0, Value::Null, json!(note)) },
        { "do": "drain", "until": { "response": 3 } },
        { "do": "shutdown" },
        { "do": "finish" },
    ]);
    let report = script(&package, &root, steps.clone());
    let records = step(&report, 3)["records"].as_array().unwrap();
    assert_eq!(assert_response(&records[0], 1, 1, OK)["result_tag"], OPENED);
    assert_header(&records[1], INITIAL_METADATA, 1);
    assert_eq!(records.len(), 3, "{records:#?}");
    assert_eq!(annotations(&records[2..]), [native(0, None, None)]);

    let charges = &labelled(&report, steps.as_array().unwrap(), "charged")["output"];
    assert_eq!(
        charges["event_bytes"],
        2 * CHARGE + "api server".len() as u64,
        "the changed record and the Response: {charges:#}"
    );
    let records = step(&report, 6)["records"].as_array().unwrap();
    assert_eq!(records.len(), 2, "{records:#?}");
    assert_eq!(
        annotations(&records[..1]),
        [native(CYAN, Some("api server"), None)]
    );
    let result = assert_response(&records[1], 1, 2, OK);
    assert_eq!(result["result_tag"], ANNOTATIONS_RESULT);
    assert_eq!(result["result"], json!({ "changed": 1 }));

    let records = step(&report, 8)["records"].as_array().unwrap();
    assert_eq!(records.len(), 1, "{records:#?}");
    let result = assert_response(&records[0], 1, 3, OK);
    assert_eq!(result["result_tag"], ANNOTATIONS_RESULT);
    assert_eq!(result["result"], json!({ "changed": 0 }));
    assert_eq!(
        sets_received(&report),
        [
            json!({ "name": "api server", "color": "cyan" }),
            json!({ "name": null, "color": null, "note": note }),
        ]
    );
    let (_, terminal) = finished(step(&report, 10));
    assert_left(terminal, 1);
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// The sixteen colour tokens, in the order of the native `CM1_COLOR_*`
/// values 1 to 16.
const TOKENS: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright-black",
    "bright-red",
    "bright-green",
    "bright-yellow",
    "bright-blue",
    "bright-magenta",
    "bright-cyan",
    "bright-white",
];

/// #1210 Library (exact native mapping of the colours): a Set of each
/// `CM1_COLOR_*` value from 1 to 16 reaches the daemon as its token, and
/// the Annotations changed holding that token arrives as the same value.
#[test]
fn installed_library_maps_every_colour_to_its_token() {
    let package = Package::new();
    let root = root(&package);
    let answers = TOKENS.map(|token| {
        let painted = changed(Value::Null, json!(token), Value::Null);
        vec![painted, stored(true)]
    });
    let fake = peer(
        &ANNOTATING,
        vec![initial(json!("t")), unset()],
        answers.to_vec(),
    );
    let mut steps = vec![
        json!({ "do": "create", "peer": fake }),
        json!({ "do": "submit", "request": open(1, &REQUIRED, &ASKED) }),
        json!({ "do": "run" }),
        json!({ "do": "drain", "until": { "tag": ANNOTATIONS } }),
    ];
    for color in 1..=16 {
        let request = set(color + 1, COLOR, color, Value::Null, Value::Null);
        steps.extend([
            json!({ "do": "submit", "request": request }),
            json!({ "do": "drain", "until": { "response": color + 1 },
                    "as": format!("colour {color}") }),
        ]);
    }
    steps.extend([
        json!({ "do": "shutdown" }),
        json!({ "do": "finish", "as": "finished" }),
    ]);
    let report = script(&package, &root, json!(steps));
    for color in 1..=16 {
        let drained = labelled(&report, &steps, &format!("colour {color}"));
        let records = drained["records"].as_array().unwrap();
        assert_eq!(annotations(records), [native(color, None, None)]);
        assert_ok(records.last().unwrap(), 1, color + 1, ANNOTATIONS_RESULT);
    }
    let sent = TOKENS.map(|token| json!({ "color": token }));
    assert_eq!(sets_received(&report), sent);
    let (_, terminal) = finished(labelled(&report, &steps, "finished"));
    assert_left(terminal, 1);
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// #1210 Library (a real daemon): a session coloured black and then bright
/// black reports each as its `CM1_COLOR_*` value, before the success of the
/// Set that chose it, and an instance opened afterwards gets the last one as
/// the session's initial annotations.
#[test]
fn installed_library_sets_black_and_bright_black_on_a_real_daemon() {
    let package = Package::new();
    let root = root(&package);
    let session = Session::detached(&package, &root);
    let on = |instance: &str, mut step: Value| {
        step["instance"] = json!(instance);
        step
    };
    let opening = |instance: &str, generation: u64| {
        [
            json!({ "do": "create", "startup": session.startup(&package, generation) }),
            json!({ "do": "submit", "request": open(1, &REQUIRED, &ASKED) }),
            json!({ "do": "run" }),
            json!({ "do": "drain", "until": { "tag": ANNOTATIONS },
                    "as": format!("{instance} opened") }),
        ]
        .map(|step| on(instance, step))
    };
    let paint = |id: u64, color: u64| {
        let request = set(id, COLOR, color, Value::Null, Value::Null);
        [
            json!({ "do": "submit", "request": request }),
            json!({ "do": "drain", "until": { "response": id }, "as": format!("set {id}") }),
        ]
        .map(|step| on("first", step))
    };
    let leaving = |instance: &str| {
        [
            json!({ "do": "shutdown" }),
            json!({ "do": "finish", "as": format!("{instance} ended") }),
        ]
        .map(|step| on(instance, step))
    };
    let steps = [
        opening("first", 1).to_vec(),
        paint(2, BLACK).to_vec(),
        paint(3, BRIGHT_BLACK).to_vec(),
        opening("second", 2).to_vec(),
        leaving("first").to_vec(),
        leaving("second").to_vec(),
    ]
    .concat();
    let report = script(&package, &root, json!(steps));
    let records = |label: &str| {
        let drained = labelled(&report, &steps, label);
        drained["records"].as_array().unwrap().clone()
    };
    assert_eq!(
        annotations(&records("first opened")),
        [native(0, None, None)]
    );
    for (id, color) in [(2, BLACK), (3, BRIGHT_BLACK)] {
        let records = records(&format!("set {id}"));
        assert_eq!(records.len(), 2, "{records:#?}");
        assert_eq!(annotations(&records[..1]), [native(color, None, None)]);
        let result = assert_ok(&records[1], 1, id, ANNOTATIONS_RESULT);
        assert_eq!(*result, json!({ "changed": 1 }));
    }
    let opened = records("second opened");
    let initial = opened.last().unwrap();
    assert_header(initial, ANNOTATIONS, 2);
    assert_eq!(initial["annotations"], native(BRIGHT_BLACK, None, None));
    for (generation, instance) in [(1, "first"), (2, "second")] {
        let (_, terminal) = finished(labelled(&report, &steps, &format!("{instance} ended")));
        assert_left(terminal, generation);
    }
    assert_all_released(&report["ledger"]);
    session.end();
    package.assert_clean();
}

/// #607 Library (local rejection): `submit` refuses each malformed Set
/// annotations synchronously with `invalid_argument`, retaining nothing: no
/// field, an unknown bit, a colour or text outside the mask, a colour past
/// 16, a name of 65 characters or with a control character or invalid
/// UTF-8, a note of 4,097 bytes or with a carriage return, an empty but
/// nonnull buffer, and a null one with a length. A name of 64 four-byte characters, the brightest
/// colour and a note of 4,096 bytes are accepted, and cancelled by
/// shutdown. Nothing reaches the daemon.
#[test]
fn installed_library_rejects_malformed_set_annotations_locally() {
    let package = Package::new();
    let none = Value::Null;
    let long_name = json!({ "prefix": "", "fill": "x", "length": 65 });
    let long_note = json!({ "prefix": "", "fill": "x", "length": 4_097 });
    let malformed = [
        set(2, 0, 0, none.clone(), none.clone()),
        set(2, 8, 0, none.clone(), none.clone()),
        set(2, NAME | 8, 0, json!("a"), none.clone()),
        set(2, NAME, CYAN, json!("a"), none.clone()),
        set(2, COLOR, CYAN, json!("a"), none.clone()),
        set(2, COLOR, CYAN, none.clone(), json!("a")),
        set(2, COLOR, 17, none.clone(), none.clone()),
        set(2, NAME, 0, long_name, none.clone()),
        set(2, NAME, 0, json!("a\tb"), none.clone()),
        set(2, NAME, 0, json!({ "hex": "61ff" }), none.clone()),
        set(2, NAME, 0, json!({ "dangling": true }), none.clone()),
        set(2, NAME, 0, json!({ "null": 1 }), none.clone()),
        set(2, NOTE, 0, none.clone(), long_note),
        set(2, NOTE, 0, none.clone(), json!("a\r\nb")),
    ];
    let largest = set(
        2,
        NAME | COLOR | NOTE,
        BRIGHT_WHITE,
        json!("😀".repeat(64)),
        json!({ "prefix": "", "fill": "\n", "length": 4_096 }),
    );
    let fake = peer(&ANNOTATING, vec![initial(json!("t")), unset()], vec![]);
    let mut steps = vec![json!({ "do": "create", "peer": fake })];
    steps.extend(
        malformed
            .iter()
            .map(|request| json!({ "do": "submit", "request": request, "as": "malformed" })),
    );
    steps.extend([
        json!({ "do": "submit", "request": largest, "as": "largest" }),
        json!({ "do": "snapshot", "as": "queued" }),
        json!({ "do": "shutdown" }),
        json!({ "do": "run" }),
        json!({ "do": "finish", "as": "finished" }),
    ]);
    let report = script(&package, &root(&package), json!(steps));
    let refused: Vec<usize> = (0..steps.len())
        .filter(|index| steps[*index]["as"] == "malformed")
        .collect();
    assert_eq!(refused.len(), malformed.len());
    for index in refused {
        let call = step(&report, index);
        assert_failure(call, INVALID_ARGUMENT, "invalid_argument");
    }
    assert_success(labelled(&report, &steps, "largest"));
    let queued = &labelled(&report, &steps, "queued")["output"];
    assert_eq!(queued["request_records"], 1, "{queued:#}");
    assert_eq!(queued["request_bytes"], REQUEST + 256 + 4_096, "{queued:#}");
    let (records, _) = finished(labelled(&report, &steps, "finished"));
    assert_rejected(&records[0], 1, 2, ORIGIN_LIBRARY, "cancelled");
    assert!(sets_received(&report).is_empty());
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// #607 Library (unavailable annotations): an Open whose daemon did not
/// select `annotations-v1` gets no annotations record, and a Set is
/// rejected by the library with `unsupported_capability` and never sent.
#[test]
fn installed_library_refuses_a_set_without_the_family() {
    let package = Package::new();
    let root = root(&package);
    let fake = peer(&SELECTED, vec![initial(json!("t"))], vec![]);
    let steps = json!([
        { "do": "create", "peer": fake },
        { "do": "submit", "request": open(1, &REQUIRED, &ASKED) },
        { "do": "run" },
        { "do": "drain", "until": { "tag": INITIAL_METADATA } },
        { "do": "submit", "request": set(2, NAME, 0, json!("api"), Value::Null) },
        { "do": "drain", "until": { "response": 2 } },
        { "do": "shutdown" },
        { "do": "finish" },
    ]);
    let report = script(&package, &root, steps);
    let records = step(&report, 5)["records"].as_array().unwrap();
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_rejected(&records[0], 1, 2, ORIGIN_LIBRARY, "unsupported_capability");
    assert!(sets_received(&report).is_empty());
    let (records, terminal) = finished(step(&report, 7));
    assert!(annotations(&records).is_empty());
    assert_left(terminal, 1);
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// #607 Fault: an annotations record on a connection that did not select
/// `annotations-v1`, one before the Initial metadata, another record where
/// the initial annotations must follow the Initial metadata, a present
/// empty value and a value over its bound are each `invalid_record`. Each
/// fails the connection with a diagnostic and failed terminal evidence
/// with passive retry; nothing after the Open's Response and the Initial
/// metadata is delivered.
#[test]
fn installed_library_fails_the_connection_on_annotations_faults() {
    let package = Package::new();
    let root = root(&package);
    let ready = || initial(json!("t"));
    let long = "x".repeat(65);
    let cases = [
        (
            "unselected",
            peer(&SELECTED, vec![ready(), unset()], vec![]),
        ),
        ("early", peer(&ANNOTATING, vec![unset(), ready()], vec![])),
        (
            "between",
            peer(
                &ANNOTATING,
                vec![ready(), title_changed(json!("u")), unset()],
                vec![],
            ),
        ),
        (
            "empty",
            peer(
                &ANNOTATING,
                vec![ready(), changed(json!(""), Value::Null, Value::Null)],
                vec![],
            ),
        ),
        (
            "oversized",
            peer(
                &ANNOTATING,
                vec![ready(), changed(json!(long), Value::Null, Value::Null)],
                vec![],
            ),
        ),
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
    for (index, (name, _)) in cases.iter().enumerate() {
        let (records, terminal) = finished(step(&report, index * 5 + 4));
        assert_eq!(assert_response(&records[0], 1, 1, OK)["result_tag"], OPENED);
        assert_diagnostic(
            records.last().unwrap(),
            1,
            ORIGIN_TRANSPORT,
            "invalid_record",
        );
        let broken = (CLIENT_FAILED, RETRY_PASSIVE, LEAVE_NOT_REQUIRED);
        let error = Some((ORIGIN_TRANSPORT, "invalid_record"));
        assert_terminal(terminal, 1, broken, error);
        assert!(annotations(&records).is_empty(), "{name}: {records:#?}");
        let delivered = if *name == "early" { 2 } else { 3 };
        assert_eq!(records.len(), delivered, "{name}: {records:#?}");
    }
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// #607 Library (request charge): a Set annotations is charged its request
/// and its name's and note's bytes. With `request_bytes` four bytes past
/// one request, one whose name and note take five bytes is `queue_full`
/// and one taking exactly four is accepted, and cancelled by shutdown.
#[test]
fn installed_library_charges_a_set_against_request_bytes() {
    let package = Package::new();
    let fake = peer(&ANNOTATING, vec![initial(json!("t")), unset()], vec![]);
    let limits = json!({ "request_bytes": REQUEST + 4 });
    let steps = vec![
        json!({ "do": "create", "peer": fake, "startup": { "limits": limits } }),
        json!({ "do": "submit", "as": "over",
                "request": set(2, NAME | NOTE, 0, json!("abc"), json!("de")) }),
        json!({ "do": "submit", "as": "at",
                "request": set(2, NAME | NOTE, 0, json!("ab"), json!("cd")) }),
        json!({ "do": "snapshot", "as": "queued" }),
        json!({ "do": "shutdown" }),
        json!({ "do": "run" }),
        json!({ "do": "finish", "as": "finished" }),
    ];
    let report = script(&package, &root(&package), json!(steps));
    assert_failure(labelled(&report, &steps, "over"), FULL, "queue_full");
    assert_success(labelled(&report, &steps, "at"));
    let queued = &labelled(&report, &steps, "queued")["output"];
    assert_eq!(queued["request_bytes"], REQUEST + 4, "{queued:#}");
    let (records, _) = finished(labelled(&report, &steps, "finished"));
    assert_rejected(&records[0], 1, 2, ORIGIN_LIBRARY, "cancelled");
    assert!(sets_received(&report).is_empty());
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// #607 Library (the initial annotations are protected progress, a change
/// is ordinary work): with an event allowance of four records, two of them
/// the progress reserve, the Open's Response and the Initial metadata fill
/// the ordinary room, and the initial annotations go in the reserve. The
/// changes after them wait, never in the reserve, until the caller drains,
/// and then arrive in order.
#[test]
fn installed_library_holds_annotations_changes_out_of_the_progress_reserve() {
    let package = Package::new();
    let root = root(&package);
    let fake = peer(
        &ANNOTATING,
        vec![
            initial(json!("t")),
            unset(),
            changed(json!("a"), Value::Null, Value::Null),
            changed(json!("b"), Value::Null, Value::Null),
        ],
        vec![],
    );
    let limits = json!({ "event_records": 4, "progress_records": 2 });
    let steps = json!([
        { "do": "create", "peer": fake, "startup": { "limits": limits } },
        { "do": "submit", "request": open(1, &REQUIRED, &ASKED) },
        { "do": "run" },
        { "do": "await_snapshot", "gauge": "event_records", "value": 3 },
        { "do": "await_peer", "frames": 2 },
        { "do": "snapshot" },
        { "do": "drain", "until": { "records": 5 } },
        { "do": "snapshot" },
        { "do": "shutdown" },
        { "do": "finish" },
    ]);
    let report = script(&package, &root, steps);
    for index in [3, 5] {
        let full = &step(&report, index)["output"];
        assert_eq!(full["event_records"], 3, "{full:#}");
    }
    let records = step(&report, 6)["records"].as_array().unwrap();
    assert_eq!(records.len(), 5, "{records:#?}");
    assert_eq!(
        annotations(&records[2..]),
        [
            native(0, None, None),
            native(0, Some("a"), None),
            native(0, Some("b"), None),
        ]
    );
    let drained = &step(&report, 7)["output"];
    assert_eq!(drained["peak_event_records"], 3, "{drained:#}");
    let (_, terminal) = finished(step(&report, 9));
    assert_left(terminal, 1);
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}
