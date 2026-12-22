//! Library layer and Fault (#99): the client library's limits and
//! accounting at their boundaries, through the installed library's frozen C
//! ABI against the host's fake daemon peer. Counters are brought near
//! exhaustion by the hooked library's `CLIMON2_LIBRARY_FAULT` (`counters:`
//! and `wire-ids:`); release archives have no hooks, so those cases run
//! only against the hooked build. Expected values are written by hand from
//! the native header, the native contract and the operational limits.

#[allow(dead_code)]
mod support;

use climon2_test_term::hook_clock::StillClock;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    thread,
};
use support::{
    Package,
    control::*,
    library::{CHARGE, archive, observe, scenario_command},
    passive::*,
};

const MAX: u64 = u64::MAX;

/// An Input of `hex` under an authority no drain has named: `submit` admits
/// it without a role, and shutdown cancels it.
fn unrouted_input(id: u64, hex: &str) -> Value {
    json!({ "tag": "input", "request_id": id, "authority": [1, 2, 2],
            "bytes": { "hex": hex } })
}

/// A snapshot that fails because a monotonic counter is exhausted: an
/// explicit `CM1_RESOURCE_LIMIT`, its output cleared.
fn assert_exhausted(snapshot: &Value) {
    assert_failure(&snapshot["call"], RESOURCE_LIMIT, "resource_limit");
    assert_eq!(
        snapshot["output"],
        json!({ "output": "zeroed" }),
        "{snapshot:#}"
    );
}

/// The four monotonic counters a successful snapshot reports.
fn counters(snapshot: &Value) -> [u64; 4] {
    assert_success(&snapshot["call"]);
    let output = &snapshot["output"];
    [
        "input_bytes_accepted",
        "display_bytes_delivered",
        "records_drained",
        "deliveries_released",
    ]
    .map(|name| output[name].as_u64().unwrap())
}

/// Steps that queue two `cancelled` Responses with one record per
/// delivery, drain and release one delivery (`at`), then the other
/// (`past`), each followed by a snapshot.
fn drained_one_by_one() -> Vec<Value> {
    vec![
        json!({ "do": "create", "startup": { "limits": { "drain_records": 1 } } }),
        json!({ "do": "submit", "request": leave(1, 1) }),
        json!({ "do": "submit", "request": leave(2, 1) }),
        json!({ "do": "shutdown" }),
        json!({ "do": "run" }),
        json!({ "do": "wait_run" }),
        json!({ "do": "drain", "until": { "records": 1 } }),
        json!({ "do": "snapshot", "as": "at" }),
        json!({ "do": "drain", "until": { "records": 1 } }),
        json!({ "do": "snapshot", "as": "past" }),
        json!({ "do": "finish", "as": "finished" }),
    ]
}

/// LIM-05 and LIM-02 Library and Fault (`counters:` hook): the snapshot's
/// monotonic counters of accepted input bytes, delivered display bytes,
/// drained records and released deliveries each reach `u64::MAX` and are
/// reported there, at the limit; one byte, record or delivery past it never
/// wraps: every later snapshot is an explicit `CM1_RESOURCE_LIMIT` with
/// its output cleared, while submit, drain, release and shutdown go on and
/// the stream ends with its terminal evidence.
#[test]
fn installed_library_snapshot_counters_never_wrap_and_fail_explicitly() {
    let package = Package::new();
    let root = root(&package);
    let steps = json!([
        { "do": "create" },
        { "do": "snapshot" },
        { "do": "submit", "request": unrouted_input(1, "414243") },
        { "do": "snapshot" },
        { "do": "submit", "request": unrouted_input(2, "44") },
        { "do": "snapshot" },
        { "do": "shutdown" },
        { "do": "run" },
        { "do": "finish" },
    ]);
    let fault = format!("counters:{},0,0,0", MAX - 3);
    let Some(report) = script_fault(&package, &root, steps, &fault) else {
        return;
    };
    assert_eq!(counters(step(&report, 1)), [MAX - 3, 0, 0, 0]);
    assert_eq!(counters(step(&report, 3)), [MAX, 0, 0, 0]);
    assert_success(step(&report, 4));
    assert_exhausted(step(&report, 5));
    let (records, terminal) = finished(step(&report, 8));
    assert_rejected(&records[0], 1, 1, ORIGIN_LIBRARY, "cancelled");
    assert_rejected(&records[1], 1, 2, ORIGIN_LIBRARY, "cancelled");
    let stopped = (CLIENT_STOPPED, RETRY_NONE, LEAVE_NOT_REQUIRED);
    assert_terminal(terminal, 1, stopped, None);

    let peer = attached_peer(json!({ "ready": [shown(PERIOD, 2, "42")] }));
    let then = [
        json!({ "do": "snapshot", "as": "at" }),
        json!({ "do": "submit", "request": ready(2, 1, CURRENT) }),
        json!({ "do": "drain", "until": { "display": "42" } }),
        json!({ "do": "snapshot", "as": "past" }),
        json!({ "do": "shutdown" }),
    ];
    let mut plan = Plan::new();
    plan.add("display", attached("display", peer, json!({}), &then));
    let fault = format!("counters:0,{},0,0", MAX - 1);
    let steps = plan.steps.clone();
    let Some(report) = script_fault(&package, &root, json!(steps), &fault) else {
        return;
    };
    let at = counters(labelled(&report, &steps, "at"));
    assert_eq!(at[..2], [0, MAX], "the attach's one Display byte");
    assert_exhausted(labelled(&report, &steps, "past"));
    let (_, terminal) = finished(step(&report, plan.finishes[0].1));
    assert_detached(terminal, 1);

    let steps = drained_one_by_one();
    for (fault, at) in [
        (format!("counters:0,0,{},0", MAX - 1), [0, 0, MAX, 1]),
        (format!("counters:0,0,0,{}", MAX - 1), [0, 0, 1, MAX]),
    ] {
        let Some(report) = script_fault(&package, &root, json!(steps), &fault) else {
            return;
        };
        assert_eq!(counters(labelled(&report, &steps, "at")), at, "{fault}");
        assert_exhausted(labelled(&report, &steps, "past"));
        let (records, terminal) = finished(labelled(&report, &steps, "finished"));
        assert!(records.is_empty(), "{records:#?}");
        assert_terminal(terminal, 1, stopped, None);
    }
    package.assert_clean();
}

/// LIM-02 Library (snapshot measurements): `input_bytes_accepted` counts
/// the bytes of every Input `submit` accepts, from its acceptance, and
/// nothing for one it rejects; `display_bytes_delivered` counts the bytes
/// of every Display drained to the caller, split at `chunk_bytes`;
/// `records_drained` and `deliveries_released` count exactly the records
/// and deliveries the host drained and released. The connection's wire
/// request IDs, which the library assigns, start at one and increase.
#[test]
fn installed_library_counts_accepted_input_and_delivered_display() {
    let package = Package::new();
    let peer = attached_peer(json!({
        "input": [
            answered("input", "ok", json!({ "kind": "input_accepted", "accepted_bytes": 3 }),
                     Value::Null),
            shown(PERIOD, 2, "6263646566"),
        ],
    }));
    let then = [
        json!({ "do": "snapshot", "as": "attached" }),
        json!({ "do": "submit", "request": input(2, 1, CURRENT, "4142434445"),
                "as": "oversized" }),
        json!({ "do": "submit", "request": input(3, 1, CURRENT, "616263"), "as": "accepted" }),
        json!({ "do": "snapshot", "as": "submitted" }),
        json!({ "do": "drain", "until": { "display": "6263646566" }, "as": "shown" }),
        json!({ "do": "snapshot", "as": "drained" }),
        json!({ "do": "shutdown" }),
    ];
    let limits = json!({ "limits": { "chunk_bytes": 4, "drain_payload_bytes": 65536 } });
    let mut plan = Plan::new();
    plan.add("a", attached("a", peer, limits, &then));
    let steps = plan.steps.clone();
    let (report, _) = plan.run(&package);
    let deliveries = |label: &str| {
        let drains = labelled(&report, &steps, label)["drains"]
            .as_array()
            .unwrap();
        let delivered = drains
            .iter()
            .filter(|drain| drain["drained"]["kind"] == DELIVERY);
        delivered.count() as u64
    };
    let attach = deliveries("attached-a");
    assert_eq!(
        counters(labelled(&report, &steps, "attached")),
        [0, 1, 6, attach],
        "Response, Initial metadata, grant, beginning, Display 41, complete"
    );
    assert_failure(
        labelled(&report, &steps, "oversized"),
        INVALID_ARGUMENT,
        "invalid_argument",
    );
    assert_success(labelled(&report, &steps, "accepted"));
    assert_eq!(
        counters(labelled(&report, &steps, "submitted")),
        [3, 1, 6, attach]
    );
    let shown = drained(&report, &steps, "shown");
    assert_eq!(tags(&shown), [RESPONSE, DISPLAY, DISPLAY], "{shown:#?}");
    assert_eq!(
        counters(labelled(&report, &steps, "drained")),
        [3, 1 + 5, 6 + 3, attach + deliveries("shown")]
    );
    let peer = &report["peers"]["a"];
    assert_eq!(kinds(peer), ["hello", "open", "input", "leave"]);
    let frames = &peer["frames"];
    let wire = [1, 3].map(|frame| &frames[frame]["body"]["request_id"]);
    assert_eq!(wire, ["1", "3"], "the Open, then the Leave after Input 2");
    assert_all_released(&report["ledger"]);
}

/// LIM-05 Library (public request IDs): an ID `submit` rejects is not
/// consumed, so `u64::MAX`, refused `queue_full` once, is then accepted at
/// the limit; nothing is past it, so every later ID, `u64::MAX` again or
/// one, is `invalid_request_id` and the high-water mark never wraps.
#[test]
fn installed_library_public_request_ids_end_at_the_limit_without_wrapping() {
    let package = Package::new();
    let root = root(&package);
    let oversized = open(MAX, &REQUIRED, &["title-v1"]);
    let steps = json!([
        { "do": "create", "startup": { "limits": { "request_bytes": REQUEST } } },
        { "do": "submit", "request": oversized },
        { "do": "submit", "request": leave(MAX, 1) },
        { "do": "submit", "request": leave(MAX, 1) },
        { "do": "submit", "request": leave(1, 1) },
        { "do": "shutdown" },
        { "do": "run" },
        { "do": "finish" },
    ]);
    let report = script(&package, &root, steps);
    assert_failure(step(&report, 1), FULL, "queue_full");
    assert_success(step(&report, 2));
    for past in [3, 4] {
        let call = step(&report, past);
        assert_failure(call, INVALID_REQUEST_ID, "invalid_request_id");
    }
    let (records, _) = finished(step(&report, 7));
    assert_eq!(records.len(), 1, "{records:#?}");
    assert_rejected(&records[0], 1, MAX, ORIGIN_LIBRARY, "cancelled");
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// LIM-05 Library and Fault (`wire-ids:` hook): the library assigns each
/// connection's wire request IDs and never wraps them. The Open takes the
/// last one, `u64::MAX`, at the limit; one past it, a Ready and an explicit
/// Leave are each rejected with library `resource_limit`, never sent, and
/// the role goes on; shutdown's own Leave cannot be sent either, so the
/// stream ends with that Leave failed, the client failed with
/// `resource_limit` and no retry. The fake daemon received the Open alone.
#[test]
fn installed_library_refuses_requests_past_the_last_wire_id_unsent() {
    let package = Package::new();
    let then = [
        json!({ "do": "submit", "request": ready(2, 1, CURRENT) }),
        json!({ "do": "submit", "request": leave(3, 1) }),
        json!({ "do": "drain", "until": { "response": 3 }, "as": "refused" }),
        json!({ "do": "shutdown" }),
    ];
    let mut plan = Plan::new();
    plan.add(
        "a",
        attached("a", attached_peer(json!({})), json!({}), &then),
    );
    let steps = plan.steps.clone();
    let root = root(&package);
    let fault = format!("wire-ids:{}", MAX - 1);
    let Some(report) = script_fault(&package, &root, json!(steps), &fault) else {
        return;
    };
    let refused = drained(&report, &steps, "refused");
    assert_eq!(refused.len(), 2, "{refused:#?}");
    assert_rejected(&refused[0], 1, 2, ORIGIN_LIBRARY, "resource_limit");
    assert_rejected(&refused[1], 1, 3, ORIGIN_LIBRARY, "resource_limit");
    let (records, terminal) = finished(step(&report, plan.finishes[0].1));
    assert!(records.is_empty(), "{records:#?}");
    assert_terminal(
        terminal,
        1,
        (CLIENT_FAILED, RETRY_NONE, LEAVE_FAILED),
        Some((ORIGIN_LIBRARY, "resource_limit")),
    );
    let peer = &report["peers"]["a"];
    assert_eq!(kinds(peer), ["hello", "open"]);
    assert_eq!(peer["frames"][1]["body"]["request_id"], MAX.to_string());
    assert_all_released(&report["ledger"]);
}

/// LIM-04 Library and Fault (descriptor exhaustion): with no descriptor
/// left in the process when the Open executes, the library cannot read the
/// session metadata; the Open is rejected with library `resource_limit`,
/// never sent, and the stream ends failed with that error and a passive
/// retry: explicit, never silent, and never reported as the session's
/// absence. Nothing reached the fake daemon.
#[test]
fn installed_library_reports_descriptor_exhaustion_explicitly() {
    let package = Package::new();
    let root = root(&package);
    let steps = json!([
        { "do": "create", "peer": passive_peer(json!([])) },
        { "do": "submit", "request": open(1, &REQUIRED, &[]) },
        { "do": "limit_descriptors", "free": 0 },
        { "do": "run" },
        { "do": "wait_run" },
        { "do": "restore_descriptors" },
        { "do": "finish" },
    ]);
    let report = script(&package, &root, steps);
    let (records, terminal) = finished(step(&report, 6));
    assert_eq!(tags(&records), [RESPONSE, DIAGNOSTIC], "{records:#?}");
    assert_rejected(&records[0], 1, 1, ORIGIN_LIBRARY, "resource_limit");
    assert_diagnostic(&records[1], 1, ORIGIN_LIBRARY, "resource_limit");
    assert_terminal(
        terminal,
        1,
        (CLIENT_FAILED, RETRY_PASSIVE, LEAVE_NOT_REQUIRED),
        Some((ORIGIN_LIBRARY, "resource_limit")),
    );
    assert!(kinds(&report["peers"]["a"]).is_empty());
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// LIM-02 Library (the progress reserve is not room for ordinary work):
/// each accepted request reserves its outcome in the event allowance less
/// the progress reserve, never in the reserve. With room for exactly two
/// outcomes and one more record (#1267) outside a reserve of one record, or
/// of one outcome's bytes, two Leaves are accepted at the limit and a third
/// is `queue_full`, though the whole allowance would hold it.
#[test]
fn installed_library_keeps_the_progress_reserve_from_submitted_work() {
    let package = Package::new();
    let root = root(&package);
    let reserve = CHARGE + 1024;
    let cases = [
        json!({ "event_records": 4, "progress_records": 1 }),
        json!({ "event_bytes": 4 * reserve, "progress_bytes": reserve,
                "metadata_record_bytes": 1024 }),
    ];
    let mut steps = Vec::new();
    for (index, limits) in cases.iter().enumerate() {
        let name = index.to_string();
        let submit =
            |request: Value| json!({ "do": "submit", "instance": name, "request": request });
        steps.extend([
            json!({ "do": "create", "instance": name, "startup": { "limits": limits } }),
            submit(leave(1, 1)),
            submit(leave(2, 1)),
            submit(leave(3, 1)),
            json!({ "do": "shutdown", "instance": name }),
            json!({ "do": "run", "instance": name }),
            json!({ "do": "finish", "instance": name }),
        ]);
    }
    let report = script(&package, &root, json!(steps));
    for (index, limits) in cases.iter().enumerate() {
        let start = index * 7;
        assert_success(step(&report, start + 1));
        assert_success(step(&report, start + 2));
        let full = step(&report, start + 3);
        assert_eq!(full["code"], FULL, "{limits}: {full:#}");
        assert_failure(full, FULL, "queue_full");
        let (records, _) = finished(step(&report, start + 6));
        assert_eq!(records.len(), 2, "{limits}: {records:#?}");
    }
    assert_all_released(&report["ledger"]);
    package.assert_clean();
}

/// LIM-02 Library and Fault (protected progress stays serviceable): with
/// an event allowance of four records, two of them the progress reserve,
/// and a Ready's outcome reserved, a Display fills the ordinary room at its
/// limit; the Command final after it, a protected record, is queued into
/// the reserve although nothing was drained; the next Display, one past
/// the ordinary room, waits, never dropped, until the caller releases the
/// first delivery, and then arrives in order.
#[test]
fn installed_library_serves_protected_records_from_the_progress_reserve() {
    let package = Package::new();
    let peer = attached_peer(json!({
        "ready": [
            shown(PERIOD, 2, "42"),
            command_final(json!({ "kind": "exit", "code": 0 })),
            shown(PERIOD, 2, "43"),
        ],
    }));
    let then = [
        json!({ "do": "submit", "request": ready(2, 1, CURRENT) }),
        json!({ "do": "await_snapshot", "gauge": "event_records", "value": 2 }),
        json!({ "do": "drain", "keep": true, "as": "reserved" }),
        json!({ "do": "release" }),
        json!({ "do": "drain", "until": { "display": "43" }, "as": "waited" }),
        json!({ "do": "shutdown" }),
    ];
    // The next Display waits until a release, never long enough to stall.
    let limits = json!({ "limits": {
        "event_records": 4, "progress_records": 2, "delivery_stall_ms": 30_000 } });
    let mut plan = Plan::new();
    plan.add("a", attached("a", peer, limits, &then));
    let steps = plan.steps.clone();
    let (report, finishes) = plan.run(&package);
    let reserved = drained(&report, &steps, "reserved");
    assert_eq!(tags(&reserved), [DISPLAY, FINAL], "{reserved:#?}");
    assert_eq!(display(&reserved, 1, [PERIOD, 2]), "42");
    assert_final(&reserved[1], 1, &native_command(EXIT, 0, None));
    let waited = drained(&report, &steps, "waited");
    assert_eq!(tags(&waited), [DISPLAY], "{waited:#?}");
    assert_eq!(display(&waited, 1, [PERIOD, 2]), "43");
    let (_, terminal) = finished(step(&report, finishes[0].1));
    assert_detached(terminal, 1);
    assert_all_released(&report["ledger"]);
}

/// The fake daemon's attach whose restoration sends `steps` after its
/// beginning, in place of one Display and the complete.
fn restoring_peer(steps: Vec<Value>) -> Value {
    let mut records = attach_records(&ATTACHED);
    records.truncate(4);
    records.extend(steps);
    let mut peer = attached_peer(json!({}));
    peer["open"] = json!(records);
    peer
}

/// The restoration stall deadline of every case: many times the pause
/// between the fake daemon's paced Displays.
const STALL_MS: u64 = 5_000;
/// The pause after each of the fake daemon's paced Displays.
const PACE_MS: u64 = 250;
/// The pause before each of a later Title changed: 4 s.
const LATER_MS: u64 = 4_000;
/// The marks the release-timing suite holds for [`PACE_MS`] and
/// [`LATER_MS`] against a release archive, whose library has no hook clock
/// (`xtask/src/release_timing/bounds.rs`).
const PACED: &str = "lim-01 paced";
const LATER: &str = "lim-01 later";

/// One restoration deadline case, built in turn: the fake daemon's records
/// after the beginning, `restoration_total_ms`, and the host's steps, which
/// drain each record before the daemon goes on. The library's clock stands
/// still, and each of the daemon's pauses moves it on only once the host
/// has drained what came before, so every record is queued at the time
/// the case gives it, however slowly the machine runs. A release
/// archive's library keeps the system's clock, and there the
/// release-timing suite holds each pause in real time; in any other
/// archive run a pause lets no time pass, but the daemon still waits for
/// the host's drain, so the case checks behaviour with no real-time bound.
struct Restoration {
    name: &'static str,
    total_ms: u64,
    records: Vec<Value>,
    /// The host's steps after `run`: drains and the files that end the
    /// daemon's pauses.
    steps: Vec<Value>,
    /// Where the files that end the daemon's pauses go.
    root: PathBuf,
    /// The library's time once the daemon's pauses so far have passed, in
    /// milliseconds past its clock's origin.
    at: u64,
    /// The tags of every record the host drains, then the diagnostic.
    expected: Vec<u64>,
}

impl Restoration {
    fn new(name: &'static str, total_ms: u64, root: &Path) -> Self {
        Self {
            name,
            total_ms,
            records: Vec::new(),
            steps: Vec::new(),
            root: root.to_owned(),
            at: 0,
            expected: Vec::new(),
        }
    }

    /// The daemon sends `record`, and the host drains until `until`.
    fn sends(mut self, record: Value, until: Value) -> Self {
        let label = format!("{}-{}", self.name, self.steps.len());
        self.records.push(record);
        self.steps
            .push(json!({ "do": "drain", "until": until, "as": label }));
        self
    }

    /// The daemon pauses `millis` once the host has drained what it sent;
    /// against an archive, as long as the release-timing suite holds
    /// `hold`, if any.
    fn pauses(mut self, millis: u64, hold: Option<&str>) -> Self {
        let after = self
            .root
            .join(format!("{}-{}", self.name, self.steps.len()));
        let after = after.to_str().unwrap();
        self.at += millis;
        let pause = json!({ "until_ms": self.at, "after": after, "hold": hold });
        self.records.push(json!({ "pause": pause }));
        self.steps.push(json!({ "do": "touch", "path": after }));
        self
    }

    /// `count` Displays, each followed by [`PACE_MS`].
    fn paced(self, count: usize) -> Self {
        (0..count).fold(self, |case, _| {
            case.sends(shown(PERIOD, 2, "41"), until_tag(DISPLAY))
                .pauses(PACE_MS, Some(PACED))
        })
    }

    /// The restoration's complete.
    fn completes(self) -> Self {
        self.sends(complete(PERIOD, 2), until_tag(RESTORATION_COMPLETE))
    }

    /// Two Title changed records, [`LATER_MS`] and twice that after what
    /// went before.
    fn titled_later(self) -> Self {
        ["a", "b"].into_iter().fold(self, |case, title| {
            case.pauses(LATER_MS, Some(LATER))
                .sends(title_changed(json!(title)), until_tag(TITLE))
        })
    }

    /// The daemon sends nothing more, and the host drains until the
    /// failure a deadline brings.
    fn stops(mut self) -> Self {
        let label = format!("{}-{}", self.name, self.steps.len());
        self.records.push(json!("hold"));
        let until = until_tag(RESTORATION_COMPLETE);
        self.steps
            .push(json!({ "do": "drain", "until": until, "as": label }));
        self
    }

    /// The host drains `displays` Displays, then `after`.
    fn expects(mut self, displays: usize, after: &[u64]) -> Self {
        self.expected = restored_tags(displays, after);
        self
    }
}

/// The tags of an attach's records before its restoration's first
/// Display, then `displays` Displays, then `after`.
fn restored_tags(displays: usize, after: &[u64]) -> Vec<u64> {
    let mut tags = vec![RESPONSE, INITIAL_METADATA, GRANTED, RESTORATION_BEGIN];
    tags.extend([DISPLAY].repeat(displays));
    tags.extend(after);
    tags
}

fn until_tag(tag: u64) -> Value {
    json!({ "tag": tag })
}

/// LIM-01 Library and Fault (`restoration_stall_ms` and
/// `restoration_total_ms`): a restoration is timed from its beginning
/// until its complete or a revocation. With a 5 s stall deadline, 28
/// Displays 250 ms apart keep a restoration alive for 7 s, each queued
/// Display restarting the deadline, and it completes; one that stops after
/// a Display fails the connection with library `timeout` at the stall
/// deadline. With a 6 s total deadline, a restoration of two such
/// Displays completes, and one of 24, its last pause ending at the total
/// deadline, fails the same way there though no gap stalls. Either failure
/// calls for a passive retry, and the records before it stay delivered.
/// Once a restoration completes, or is revoked, its deadlines no longer
/// apply: the connection outlives the stall deadline by 3 s with no
/// Display, and the attachment detaches cleanly. Each case's library
/// stands its clock still, and the fake daemon moves it on (see
/// [`Restoration`]); against a release archive, the release-timing suite
/// holds the daemon's pauses in real time (#1798), and the hosted archive
/// job checks the same outcomes with no pause lasting (see [`stall_ms`]).
#[test]
fn installed_library_bounds_a_restoration_by_its_stall_and_total_deadlines() {
    let package = Package::new();
    let root = root(&package);
    let display = || shown(PERIOD, 2, "41");
    let cases = [
        Restoration::new("stall-within", 60_000, &root)
            .paced(28)
            .completes()
            .titled_later()
            .expects(28, &[RESTORATION_COMPLETE, TITLE, TITLE]),
        Restoration::new("stall-past", 60_000, &root)
            .sends(display(), until_tag(DISPLAY))
            .pauses(STALL_MS, None)
            .stops()
            .expects(1, &[DIAGNOSTIC]),
        Restoration::new("total-within", 6_000, &root)
            .paced(2)
            .completes()
            .expects(2, &[RESTORATION_COMPLETE]),
        // The 24th Display's pause ends at the total deadline.
        Restoration::new("total-past", 6_000, &root)
            .paced(24)
            .stops()
            .expects(24, &[DIAGNOSTIC]),
        Restoration::new("revoked", 60_000, &root)
            .paced(1)
            .sends(revoked(PERIOD, 2, "takeover"), until_tag(REVOKED))
            .titled_later()
            .expects(1, &[REVOKED, TITLE, TITLE]),
    ];
    thread::scope(|scope| {
        let hosts: Vec<_> = (cases.iter())
            .map(|case| (case, scope.spawn(|| run_restoration(&package, &root, case))))
            .collect();
        for (case, host) in hosts {
            let (records, terminal) = host.join().unwrap();
            assert_restoration(case, &records, &terminal);
        }
    });
}

/// Runs one restoration case in a host of its own, beside the others: its
/// instance attaches, drains in turn, then shuts down within its deadlines
/// or waits for the run past them. The records it drained, its terminal
/// evidence.
fn run_restoration(package: &Package, root: &Path, case: &Restoration) -> (Vec<Value>, Value) {
    let limits = json!({ "limits": {
        "restoration_stall_ms": stall_ms(case), "restoration_total_ms": case.total_ms } });
    let peer = restoring_peer(case.records.clone());
    let mut steps = vec![
        json!({ "do": "create", "peer": peer, "startup": limits }),
        json!({ "do": "submit", "request": interactive(1, 80, 24) }),
        json!({ "do": "run" }),
    ];
    steps.extend(case.steps.iter().cloned());
    let past = case.name.ends_with("past");
    steps.push(json!({ "do": if past { "wait_run" } else { "shutdown" } }));
    let mut plan = Plan::new();
    plan.add(
        case.name,
        steps
            .into_iter()
            .map(|mut step| {
                step["instance"] = json!(case.name);
                step
            })
            .collect(),
    );
    let input = json!({ "root": root.to_str().unwrap(), "steps": plan.steps });
    let mut host = scenario_command(package, "script", &input);
    // The library's clock stands still until the fake daemon moves it; a
    // release archive's library has none.
    let clock = StillClock::stopped(root.join(format!("{}.clock", case.name)));
    if !archive() {
        host.env("CLIMON2_CLIENT_CLOCK", clock.file());
    }
    let report = observe(host);
    assert_all_released(&report["ledger"]);
    let labels = (case.steps.iter()).filter_map(|step| step["as"].as_str());
    let records = labels
        .flat_map(|label| drained(&report, &plan.steps, label))
        .collect();
    let terminal = finished(step(&report, plan.finishes[0].1)).1.clone();
    (records, terminal)
}

/// The stall deadline of `case`: [`STALL_MS`], except for total-past
/// against an archive outside the release-timing suite. There no pause
/// lets real time pass, so its Displays all cross at once and its final
/// hold reaches a 5 s stall before the 6 s total; a stall deadline as long
/// as the total leaves the total deadline to end it, as a test build's
/// clock and the suite's held pauses do with [`STALL_MS`].
fn stall_ms(case: &Restoration) -> u64 {
    let unpaced = archive() && !climon2_test_term::release_timing::active();
    match case.name {
        "total-past" if unpaced => case.total_ms,
        _ => STALL_MS,
    }
}

/// One restoration case's outcome: exactly its records; then, within its
/// deadlines or ended by a revocation, a clean detach, or, past a
/// deadline, `timeout` naming the deadline its name starts with, and a
/// passive retry.
fn assert_restoration(case: &Restoration, records: &[Value], terminal: &Value) {
    let name = case.name;
    // Against an archive the daemon's pauses are real, and how many
    // Displays cross before the total deadline is the machine's.
    let displays = records.len().saturating_sub(5);
    let expected = match archive() && name == "total-past" {
        true => restored_tags(displays, &[DIAGNOSTIC]),
        false => case.expected.clone(),
    };
    assert_eq!(tags(records), expected, "{name}: {records:#?}");
    if !name.ends_with("past") {
        return assert_detached(terminal, 1);
    }
    let last = records.last().unwrap();
    assert_diagnostic(last, 1, ORIGIN_LIBRARY, "timeout");
    let message = last["diagnostic"]["message"].as_str().unwrap();
    let deadline = match name {
        "stall-past" => "restoration_stall_ms",
        _ => "restoration_total_ms",
    };
    assert!(message.contains(deadline), "{name}: {message}");
    assert_terminal(
        terminal,
        1,
        (CLIENT_FAILED, RETRY_PASSIVE, LEAVE_NOT_REQUIRED),
        Some((ORIGIN_LIBRARY, "timeout")),
    );
}

/// A Display of `count` bytes `byte`, too long to spell in hexadecimal.
fn filled(byte: u8, count: u64) -> Value {
    let authority = format!("{PERIOD:016x}{:016x}", 2);
    json!({ "send": { "type": 0x49, "hex": authority, "fill": [byte, count] } })
}

/// Each Display's first byte and length among `records`.
fn filling(records: &[Value]) -> Vec<(u8, u64)> {
    let displays = tagged(records, DISPLAY).into_iter().map(|record| {
        let bytes = record["presentation"]["bytes"].as_str().unwrap();
        let first = u8::from_str_radix(&bytes[..2], 16).unwrap();
        (first, bytes.len() as u64 / 2)
    });
    displays.collect()
}

/// The fake daemon's success for each kind of request a controller sends:
/// Focus, Ready, Resize and a one-byte Input.
fn accepting(flood: Vec<Value>) -> Value {
    let ok = |kind: &str, result: Value| answered(kind, "ok", result, Value::Null);
    let focused = json!({ "kind": "focus", "changed": true, "focused": true, "accepted_bytes": 3 });
    let ready = json!({ "kind": "ready", "changed": true, "period": "2", "restoration_id": "2" });
    let flooding: Vec<Value> = [vec![ok("focus", focused.clone())], flood].concat();
    json!({
        "focus_each": [flooding],
        "focus": [ok("focus", focused)],
        "ready": [ok("ready", ready)],
        "resize": [ok("resize", json!({ "kind": "resize_accepted" }))],
        "input": [ok("input", json!({ "kind": "input_accepted", "accepted_bytes": 1 }))],
    })
}

/// LIM-02 Library and Fault (output that waits never refuses a request,
/// #1227): at the default queue limits, Displays the caller has not drained
/// fill all the room Display may use, to the byte, and more wait behind
/// them. A Ready, a Resize, a Focus and Inputs are still accepted, up to
/// `operations`; the one past it is `queue_full`, its ID not consumed.
/// Once the caller drains, every Display arrives whole and in order, then
/// every answer, and the refused request is accepted.
#[test]
fn installed_library_accepts_requests_while_display_fills_its_room() {
    const LONG: u64 = 65_520;
    let package = Package::new();
    // 983,040 ordinary bytes less sixteen outcomes of 16,688 are 716,032:
    // the first Focus's answer, ten long Displays and this one.
    let last = 716_032 - CHARGE - 10 * (CHARGE + LONG) - CHARGE;
    let lengths = [[LONG; 10].as_slice(), &[last], &[LONG; 6]].concat();
    let flood: Vec<(u8, u64)> = (b'a'..).zip(lengths).collect();
    let peer = attached_peer(accepting(
        flood
            .iter()
            .map(|(byte, count)| filled(*byte, *count))
            .collect(),
    ));
    let mut then = vec![
        json!({ "do": "submit", "request": focus(2, 1, CURRENT, 1) }),
        json!({ "do": "await_snapshot", "gauge": "event_records", "value": 12, "as": "full" }),
        json!({ "do": "submit", "request": ready(3, 1, CURRENT), "as": "3" }),
        json!({ "do": "submit", "request": resize(4, 1, CURRENT, 90, 25), "as": "4" }),
        json!({ "do": "submit", "request": focus(5, 1, CURRENT, 0), "as": "5" }),
    ];
    let typed = |id: u64| input(id, 1, CURRENT, "6b");
    then.extend(
        (6..=18).map(|id| json!({ "do": "submit", "request": typed(id), "as": id.to_string() })),
    );
    then.extend([
        json!({ "do": "submit", "request": typed(19), "as": "over" }),
        json!({ "do": "snapshot", "as": "outstanding" }),
        json!({ "do": "drain", "until": { "response": 18 }, "as": "drained" }),
        json!({ "do": "submit", "request": typed(19), "as": "19" }),
        json!({ "do": "drain", "until": { "response": 19 } }),
        json!({ "do": "shutdown" }),
    ]);
    // Only the caller ends the wait, however slow the machine is.
    let patient = json!({ "limits": { "delivery_stall_ms": 600_000, "operation_ms": 600_000 } });
    let mut plan = Plan::new();
    plan.add("a", attached("a", peer, patient, &then));
    let steps = plan.steps.clone();
    let (report, finishes) = plan.run(&package);
    for id in 3..=18 {
        assert_success(labelled(&report, &steps, &id.to_string()));
    }
    assert_failure(labelled(&report, &steps, "over"), FULL, "queue_full");
    let outstanding = &labelled(&report, &steps, "outstanding")["output"];
    assert_eq!(outstanding["operations"], 16, "{outstanding:#}");
    assert_eq!(outstanding["event_bytes"], 716_032, "{outstanding:#}");
    let records = drained(&report, &steps, "drained");
    assert_eq!(filling(&records), flood);
    let answers: Vec<_> = tagged(&records, RESPONSE)
        .iter()
        .map(|record| record["response"]["request_id"].as_u64().unwrap())
        .collect();
    assert_eq!(answers, (2..=18).collect::<Vec<_>>());
    assert_success(labelled(&report, &steps, "19"));
    let (_, terminal) = finished(step(&report, finishes[0].1));
    assert_detached(terminal, 1);
    assert_all_released(&report["ledger"]);
}

/// LIM-02 Library and Fault (what waits holds its own room only until it
/// is released, #1227): with 40 event records, four of them the progress
/// reserve, and four operations, a flood fills 32 records beside the two
/// protected ones of a restoration, and the next Display waits. Four Inputs
/// are accepted and a fifth is `queue_full`. Once everything is drained and
/// released, a second flood fills exactly as much and leaves as much room.
#[test]
fn installed_library_keeps_the_room_of_requests_through_repeated_floods() {
    let package = Package::new();
    let flood = |restoration: u64| {
        let displays = (0..40).map(|_| shown(PERIOD, restoration, "41"));
        let restored = [begin(PERIOD, restoration), complete(PERIOD, restoration)];
        restored.into_iter().chain(displays).collect::<Vec<_>>()
    };
    let mut then = accepting(flood(3));
    let again = accepting(flood(4))["focus_each"][0].clone();
    then["focus_each"].as_array_mut().unwrap().push(again);
    let mut steps = Vec::new();
    for (round, first) in [(1, 2), (2, 7)] {
        let typed = |id: u64| {
            json!({ "do": "submit", "request": input(id, 1, CURRENT, "6b"),
                                      "as": id.to_string() })
        };
        steps.extend([
            json!({ "do": "submit", "request": focus(first, 1, CURRENT, 1) }),
            json!({ "do": "await_snapshot", "gauge": "event_records", "value": 34 }),
        ]);
        steps.extend((first + 1..=first + 4).map(typed));
        steps.extend([
            json!({ "do": "submit", "request": input(first + 5, 1, CURRENT, "6b"),
                    "as": format!("over {round}") }),
            json!({ "do": "snapshot", "as": format!("full {round}") }),
            json!({ "do": "drain", "until": { "response": first + 4 },
                    "as": format!("drained {round}") }),
        ]);
    }
    steps.push(json!({ "do": "shutdown" }));
    let limits = json!({ "limits": {
        "event_records": 40, "progress_records": 4, "operations": 4,
        "delivery_stall_ms": 600_000, "operation_ms": 600_000 } });
    let mut plan = Plan::new();
    plan.add("a", attached("a", attached_peer(then), limits, &steps));
    let steps = plan.steps.clone();
    let (report, finishes) = plan.run(&package);
    for id in [3, 4, 5, 6, 8, 9, 10, 11] {
        assert_success(labelled(&report, &steps, &id.to_string()));
    }
    for round in [1, 2] {
        let over = labelled(&report, &steps, &format!("over {round}"));
        assert_failure(over, FULL, "queue_full");
        let full = &labelled(&report, &steps, &format!("full {round}"))["output"];
        assert_eq!(full["event_records"], 34, "{full:#}");
        assert_eq!(full["operations"], 4, "{full:#}");
        let records = drained(&report, &steps, &format!("drained {round}"));
        assert_eq!(tagged(&records, DISPLAY).len(), 40, "{records:#?}");
        assert_eq!(tagged(&records, RESPONSE).len(), 5, "{records:#?}");
    }
    let (_, terminal) = finished(step(&report, finishes[0].1));
    assert_detached(terminal, 1);
    assert_all_released(&report["ledger"]);
}

/// LIM-02 Library and Fault (the largest record always fits, #1267): at
/// limits `config.toml` accepts where a chunk or a metadata record is as
/// large as the whole event allowance outside the progress reserve, so
/// nothing is left for the 304 bytes a record costs, or where the reserve
/// leaves one record. The Open and an Input
/// are accepted. A Display of `chunk_bytes` that arrives before the Input's
/// answer is delivered whole, in as many records as the room beside that
/// answer needs, and so is one after it, with nothing else reserved. The
/// connection never stalls.
#[test]
fn installed_library_delivers_the_largest_chunk_at_the_tightest_limits() {
    // Beside the answer, 304 and 16,384 bytes, there is room for a record
    // of 48,544 bytes in 65,536, and then for one of 65,232.
    let chunk = json!({ "event_bytes": 131_072, "progress_bytes": 65_536 });
    let chunks = [(b'x', 48_544), (b'x', 16_992), (b'y', 65_232), (b'y', 304)];
    // Two records of 304 and 16,080 bytes share the whole allowance.
    let metadata = json!({ "event_bytes": 32_768, "progress_bytes": 16_384,
                           "chunk_bytes": 16_384 });
    let halves = [(b'x', 16_080), (b'x', 304), (b'y', 16_384)];
    // The answer and one Display share both records.
    let records = json!({ "event_records": 2, "progress_records": 1 });
    let whole = [(b'x', 65_536), (b'y', 65_536)];
    let package = Package::new();
    for (limits, length, expected) in [
        (chunk, 65_536, chunks.as_slice()),
        (metadata, 16_384, &halves),
        (records, 65_536, &whole),
    ] {
        let accepted = json!({ "kind": "input_accepted", "accepted_bytes": 1 });
        let peer = attached_peer(json!({ "input": [
            filled(b'x', length),
            answered("input", "ok", accepted, Value::Null),
            filled(b'y', length),
        ] }));
        let every = json!({ "tag": DISPLAY, "count": expected.len() });
        let then = [
            json!({ "do": "submit", "request": input(2, 1, CURRENT, "6b") }),
            json!({ "do": "drain", "until": every, "as": "drained" }),
            json!({ "do": "shutdown" }),
        ];
        let mut plan = Plan::new();
        plan.add("a", attached("a", peer, json!({ "limits": limits }), &then));
        let steps = plan.steps.clone();
        let (report, finishes) = plan.run(&package);
        let records = drained(&report, &steps, "drained");
        assert_eq!(filling(&records), expected);
        assert_response(answer(&records, 2), 1, 2, OK);
        let (_, terminal) = finished(step(&report, finishes[0].1));
        assert_detached(terminal, 1);
        assert_all_released(&report["ledger"]);
    }
}
