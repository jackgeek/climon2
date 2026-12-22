//! Library layer (ADR 0019, #1309): Yield and Retake through the installed
//! client library's frozen C ABI, against
//! real session daemons started through the packaged CLI, and against the
//! host's fake daemon peer, a stand-in daemon without `yield-v1`. Expected
//! values come from the native header and the daemon wire reference's
//! Yield and Retake pages, never from another run of the library.

#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use std::path::Path;
use support::{
    Package,
    control::*,
    library::{archive, observe, scenario_command},
    passive::*,
};

/// `CM1_YIELDED`, `CM1_RETAKEN`, `CM1_RETAKE_DECLINED` and the grant reason
/// `CM1_RETAKE_CONTROL`.
const YIELDED: u64 = 15;
const RETAKEN: u64 = 16;
const RETAKE_DECLINED: u64 = 17;
const RETAKE_CONTROL: u64 = 5;
const YIELD_FAMILY: &str = "yield-v1";
/// The session's effective geometry: its terminal client's, 120 x 30.
const GEOMETRY: [u64; 2] = [120, 30];

fn yielding(id: u64, generation: u64) -> Value {
    json!({ "tag": "yield", "request_id": id, "generation": generation })
}

/// A Retake of the instance's latest drained period.
fn retake(id: u64, generation: u64) -> Value {
    json!({ "tag": "retake", "request_id": id, "generation": generation, "period": "$period" })
}

fn on(name: &str, step: Value) -> Value {
    let mut step = step;
    step["instance"] = json!(name);
    step
}

/// The steps that register monitor instance `name` passively, asking for
/// `yield-v1`, and drain its Open's answer and Initial metadata.
fn register(name: &str, startup: Value) -> Vec<Value> {
    vec![
        json!({ "do": "create", "instance": name, "startup": startup }),
        on(
            name,
            json!({ "do": "submit", "request": open(1, &REQUIRED, &[YIELD_FAMILY]) }),
        ),
        on(name, json!({ "do": "run" })),
        on(
            name,
            json!({ "do": "drain", "until": { "tag": INITIAL_METADATA }, "as": format!("opened-{name}") }),
        ),
    ]
}

/// One `script` run over the installed library, whose clock stands still
/// unless a peer moves it, so no deadline of the library's passes because
/// the machine is slow; a release archive's library has no such clock.
fn run(package: &Package, root: &Path, steps: &[Value]) -> Value {
    let input = json!({ "root": root.to_str().unwrap(), "steps": steps });
    let mut host = scenario_command(package, "script", &input);
    if !archive() {
        host.env("CLIMON2_CLIENT_CLOCK", package.client_clock().file());
    }
    observe(host)
}

/// The families the Open the step `label` drained selected, sorted.
fn selected(report: &Value, steps: &[Value], label: &str) -> Vec<String> {
    let records = drained(report, steps, label);
    let opened = assert_ok(&records[0], 1, 1, OPENED);
    let mut selected: Vec<String> = opened["selected"]
        .as_array()
        .unwrap()
        .iter()
        .map(|token| token.as_str().unwrap().to_owned())
        .collect();
    selected.sort_unstable();
    selected
}

/// Acquire as request 2, drained through its success and restoration.
fn acquiring(name: &str) -> [Value; 2] {
    [
        on(name, json!({ "do": "submit", "request": acquire(2, 1) })),
        on(
            name,
            json!({ "do": "drain", "until": { "all": [
                { "response": 2 }, { "tag": RESTORATION_COMPLETE }] }, "as": "acquired" }),
        ),
    ]
}

/// The step that drains through request `id`'s answer, labelled `label`.
fn answered_as(id: u64, label: &str) -> Value {
    on(
        "a",
        json!({ "do": "drain", "until": { "response": id }, "as": label }),
    )
}

/// The authority Acquire request 2 was granted, in the step `acquired`.
fn acquired(report: &Value, steps: &[Value]) -> [u64; 2] {
    let records = drained(report, steps, "acquired");
    let authority = assert_restored(&records, 1, TAKE_CONTROL, GEOMETRY);
    assert_authority(assert_ok(answer(&records, 2), 1, 2, ACQUIRED), 1, authority);
    authority
}

/// A Yield's success to `id`, last among `records`, after the release of
/// `held` (Display only, resetting the focus reporting the application
/// set), and whether the connection was an attachment.
fn assert_yielded(records: &[Value], id: u64, held: [u64; 2]) {
    let (success, released) = records.split_last().unwrap();
    assert!(!released.is_empty(), "a release precedes the success");
    assert!(
        released.iter().all(|record| record["tag"] == DISPLAY),
        "{released:#?}"
    );
    assert!(display(released, 1, held).contains("1b5b3f313030346c"));
    assert_eq!(assert_ok(success, 1, id, YIELDED)["changed"], 1);
}

/// A declined Retake's success to `id`, alone among `records`: no result
/// member, and nothing else drained.
fn assert_declined(records: &[Value], id: u64) {
    assert_eq!(records.len(), 1, "a decline changes nothing: {records:#?}");
    assert_eq!(assert_ok(&records[0], 1, id, RETAKE_DECLINED), &Value::Null);
}

/// ADR 0019 Library (Yield and Retake against a real session daemon): a
/// monitor's Open that asks for `yield-v1` selects it. Its Yield as the
/// only attachment releases its presentation and answers `CM1_YIELDED`
/// changed, and the session runs on detached with no controller; a second
/// Yield, as a passive monitor connection, answers changed 0. A Retake of
/// the yielded period is granted: Control granted `CM1_RETAKE_CONTROL` in a
/// new period at the session's geometry and its restoration, then
/// `CM1_RETAKEN` naming that authority. A Retake while controlling is
/// declined, `CM1_RETAKE_DECLINED` with nothing else, and shutdown then
/// detaches the attachment the Retake made.
#[test]
fn installed_library_yields_and_retakes_by_the_period_it_held() {
    let package = Package::new();
    let root = root(&package);
    let session = Session::detached(&package, &root);
    let mut steps = register("a", session.startup(&package, 1));
    steps.extend(acquiring("a"));
    steps.extend([
        on("a", json!({ "do": "submit", "request": yielding(3, 1) })),
        answered_as(3, "yielded"),
        json!({ "do": "probe", "socket": session.socket(), "as": "after-yield" }),
        on("a", json!({ "do": "submit", "request": yielding(4, 1) })),
        answered_as(4, "passive"),
        on("a", json!({ "do": "submit", "request": retake(5, 1) })),
        on(
            "a",
            json!({ "do": "drain", "until": { "all": [
                { "response": 5 }, { "tag": RESTORATION_COMPLETE }] }, "as": "retaken" }),
        ),
        on("a", json!({ "do": "submit", "request": retake(6, 1) })),
        answered_as(6, "controlling"),
        on("a", json!({ "do": "shutdown" })),
        on("a", json!({ "do": "finish", "as": "finished" })),
    ]);
    let report = run(&package, &root, &steps);
    assert_eq!(
        selected(&report, &steps, "opened-a"),
        ["daemon-wire-v1", "monitor-v1", YIELD_FAMILY]
    );
    let held = acquired(&report, &steps);
    assert_yielded(&drained(&report, &steps, "yielded"), 3, held);
    let detached = json!({ "lifecycle": "detached", "attachments": 0, "controlled": false });
    assert_eq!(labelled(&report, &steps, "after-yield")["state"], detached);
    let passive = drained(&report, &steps, "passive");
    assert_eq!(passive.len(), 1, "{passive:#?}");
    assert_eq!(assert_ok(&passive[0], 1, 4, YIELDED)["changed"], 0);

    let retaken = drained(&report, &steps, "retaken");
    let authority = assert_restored(&retaken, 1, RETAKE_CONTROL, GEOMETRY);
    assert!(authority[0] > held[0], "a new period");
    let granted = retaken
        .iter()
        .position(|record| record["tag"] == GRANTED)
        .unwrap();
    let success = retaken
        .iter()
        .position(|record| record["response"]["request_id"] == 5)
        .unwrap();
    assert!(granted < success, "the grant precedes the Retake's success");
    assert_authority(assert_ok(&retaken[success], 1, 5, RETAKEN), 1, authority);
    assert_declined(&drained(&report, &steps, "controlling"), 6);
    let (_, terminal) = finished(labelled(&report, &steps, "finished"));
    assert_detached(terminal, 1);
    assert_all_released(&report["ledger"]);
    session.end();
    package.assert_clean();
}

/// ADR 0019 Library (hand-back and a declined Retake against a real session
/// daemon): a monitor takes control from the session's terminal client,
/// then yields. Control is handed back to the terminal client, the most
/// recently controlling remaining attachment, so the session is attached
/// and controlled again; that grant started a new period, so the monitor's
/// Retake of the period it yielded is declined and changes nothing.
#[test]
fn installed_library_hands_back_on_a_yield_and_declines_a_later_retake() {
    let package = Package::new();
    let root = root(&package);
    let mut session = Session::idle(&package, &root);
    let mut steps = register("a", session.startup(&package, 1));
    steps.extend(acquiring("a"));
    steps.extend([
        on("a", json!({ "do": "submit", "request": yielding(3, 1) })),
        answered_as(3, "yielded"),
        json!({ "do": "probe", "socket": session.socket(), "as": "after-yield" }),
        on("a", json!({ "do": "submit", "request": retake(4, 1) })),
        answered_as(4, "declined"),
        json!({ "do": "probe", "socket": session.socket(), "as": "after-retake" }),
        on("a", json!({ "do": "shutdown" })),
        on("a", json!({ "do": "finish", "as": "finished" })),
    ]);
    let report = run(&package, &root, &steps);
    let held = acquired(&report, &steps);
    assert_yielded(&drained(&report, &steps, "yielded"), 3, held);
    let handed_back = json!({ "lifecycle": "attached", "attachments": 1, "controlled": true });
    assert_eq!(
        labelled(&report, &steps, "after-yield")["state"],
        handed_back
    );
    assert_declined(&drained(&report, &steps, "declined"), 4);
    assert_eq!(
        labelled(&report, &steps, "after-retake")["state"],
        handed_back
    );
    let (rest, terminal) = finished(labelled(&report, &steps, "finished"));
    assert!(rest.is_empty(), "{rest:#?}");
    assert_left(terminal, 1);
    assert_all_released(&report["ledger"]);
    session.end();
    assert_eq!(session.terminal.wait_exit().unwrap(), 0);
    package.assert_clean();
}

/// Requests 2 and 3, a Yield and a Retake of period 1, each drained to its
/// answer.
fn yield_and_retake() -> [Value; 4] {
    [
        on("a", json!({ "do": "submit", "request": yielding(2, 1) })),
        answered_as(2, "yield"),
        on(
            "a",
            json!({ "do": "submit", "request":
            { "tag": "retake", "request_id": 3, "generation": 1, "period": 1 } }),
        ),
        answered_as(3, "retake"),
    ]
}

/// Each of the two is rejected by the library itself, never sent.
fn assert_unsupported(report: &Value, steps: &[Value]) {
    for (label, id) in [("yield", 2), ("retake", 3)] {
        let records = drained(report, steps, label);
        assert_eq!(records.len(), 1, "{records:#?}");
        assert_rejected(&records[0], 1, id, ORIGIN_LIBRARY, "unsupported_capability");
    }
}

/// ADR 0019 Library (a daemon without the family, the host's fake daemon
/// peer as its stand-in): a daemon whose hello does not advertise
/// `yield-v1` is not offered it, though the Open asks for it as optional.
/// Yield and Retake are then rejected by the library with
/// `unsupported_capability` and never reach the daemon.
#[test]
fn installed_library_never_sends_yield_or_retake_to_a_daemon_without_the_family() {
    let package = Package::new();
    let root = root(&package);
    let mut fake = opened_then(Vec::new());
    fake["leave"] = json!([leave_answer("ok", false, Value::Null)]);
    let mut steps = vec![
        json!({ "do": "create", "instance": "a", "peer": fake }),
        on(
            "a",
            json!({ "do": "submit", "request": open(1, &REQUIRED, &["title-v1", YIELD_FAMILY]) }),
        ),
        on("a", json!({ "do": "run" })),
        on(
            "a",
            json!({ "do": "drain", "until": { "tag": INITIAL_METADATA } }),
        ),
    ];
    steps.extend(yield_and_retake());
    steps.extend([
        on("a", json!({ "do": "shutdown" })),
        on("a", json!({ "do": "finish" })),
    ]);
    let report = run(&package, &root, &steps);
    let frames = report["peers"]["a"]["frames"].as_array().unwrap();
    assert_eq!(
        frames[1]["body"]["optional_capabilities"],
        json!(["title-v1"]),
        "{frames:#?}"
    );
    let kinds: Vec<&str> = frames
        .iter()
        .filter_map(|frame| frame["kind"].as_str())
        .collect();
    assert_eq!(kinds, ["open", "leave"], "{frames:#?}");
    assert_unsupported(&report, &steps);
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// ADR 0019 Library (a real session daemon without the family, by its
/// test hook): the daemon's Open does not select `yield-v1`, and the
/// library rejects Yield and Retake itself. A release archive's daemon has
/// no hooks, so archive mode skips it.
#[test]
fn installed_library_rejects_yield_and_retake_when_the_daemon_withholds_the_family() {
    if archive() {
        return;
    }
    let package = Package::new();
    let root = root(&package);
    let session = Session::withholding(&package, &root, YIELD_FAMILY);
    let mut steps = register("a", session.startup(&package, 1));
    steps.extend(yield_and_retake());
    steps.extend([
        on("a", json!({ "do": "shutdown" })),
        on("a", json!({ "do": "finish" })),
    ]);
    let report = run(&package, &root, &steps);
    assert_eq!(
        selected(&report, &steps, "opened-a"),
        ["daemon-wire-v1", "monitor-v1"]
    );
    assert_unsupported(&report, &steps);
    assert_all_released(&report["ledger"]);
    session.end();
    package.assert_clean();
}

/// ADR 0019 Library (a Yield during a restoration, #99's deadlines): a
/// Yield's success ends the restoration under way, though no complete or
/// revocation follows it: the connection outlives the restoration's stall
/// and total deadlines, reports what the daemon then sends, and leaves
/// cleanly. A release archive's library has no clock to move, so archive
/// mode skips it.
#[test]
fn installed_library_ends_a_restoration_with_a_yield() {
    if archive() {
        return;
    }
    let package = Package::new();
    let root = root(&package);
    // Each is past the default stall deadline, and the second past the
    // total too, once the host has drained what came before.
    let pause = |until: u64, after: &Path| {
        let after = after.to_str().unwrap();
        json!({ "pause": { "until_ms": until, "after": after } })
    };
    let (yielded, titled) = (root.join("yielded"), root.join("titled"));
    let selected = ["daemon-wire-v1", "monitor-v1", "title-v1", YIELD_FAMILY];
    let advertised: Vec<&str> = ADVERTISED.into_iter().chain([YIELD_FAMILY]).collect();
    let acquired = json!({ "kind": "acquired", "changed": true, "period": "2",
        "restoration_id": "2" });
    let peer = json!({
        "hello": { "json": { "capabilities": advertised } },
        "open": [opened(&selected), initial(json!("t"))],
        "acquire": [
            granted(PERIOD, 2, "acquire"),
            begin(PERIOD, 2),
            response("$acquire", "ok", acquired, Value::Null),
        ],
        "yield": [
            response("$yield", "ok", json!({ "kind": "yielded", "changed": true }), Value::Null),
            pause(6_000, &yielded),
            title_changed(json!("a")),
            pause(120_000, &titled),
            title_changed(json!("b")),
        ],
        "leave": [leave_answer("ok", false, Value::Null)],
    });
    let title = |label: &str| {
        on(
            "a",
            json!({ "do": "drain", "until": { "tag": TITLE }, "as": label }),
        )
    };
    let steps = [
        json!({ "do": "create", "instance": "a", "peer": peer }),
        on(
            "a",
            json!({ "do": "submit", "request": open(1, &REQUIRED, &["title-v1", YIELD_FAMILY]) }),
        ),
        on("a", json!({ "do": "run" })),
        on("a", json!({ "do": "submit", "request": acquire(2, 1) })),
        answered_as(2, "restoring"),
        on("a", json!({ "do": "submit", "request": yielding(3, 1) })),
        answered_as(3, "yielded"),
        json!({ "do": "touch", "path": yielded }),
        title("past the stall"),
        json!({ "do": "touch", "path": titled }),
        title("past the total"),
        on("a", json!({ "do": "shutdown" })),
        on("a", json!({ "do": "finish", "as": "finished" })),
    ];
    let report = run(&package, &root, &steps);
    let restoring = tags(&drained(&report, &steps, "restoring"));
    assert!(restoring.contains(&RESTORATION_BEGIN), "{restoring:?}");
    let records = drained(&report, &steps, "yielded");
    assert_eq!(assert_ok(&records[0], 1, 3, YIELDED)["changed"], 1);
    for label in ["past the stall", "past the total"] {
        assert_eq!(tags(&drained(&report, &steps, label)), [TITLE], "{label}");
    }
    let (rest, terminal) = finished(labelled(&report, &steps, "finished"));
    assert!(rest.is_empty(), "{rest:#?}");
    assert_left(terminal, 1);
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}
