//! Library layer (#85): client instances through the installed client
//! library's frozen C ABI, driven by the `climon2-library-host` fixture's
//! scenarios from the threads the contract names. The host's caller startup
//! memory is scrambled and unmapped as soon as `create` returns, its
//! ownership ledger shows how every library object was released, and its
//! timeline shows which thread made each call. Expected values come from the
//! native header and contract, never from another run of the library.
//!
//! Fault cases select the hooked library's `CLIMON2_LIBRARY_FAULT`; the
//! no-hooks release archive runs every other case.

#[allow(dead_code)]
mod support;

use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use support::{
    Package,
    library::{CHARGE, INSTANCE_DESCRIPTORS, archive, scenario},
    passive::RELEASE_MISMATCH,
};

const SUCCESS: u64 = 0;
const INVALID_ARGUMENT: u64 = 2;
const CLOSED: u64 = 6;
const BUSY: u64 = 7;
const WRONG_THREAD: u64 = 8;
const UNSUPPORTED_LIMIT: u64 = 9;
const RESOURCE_LIMIT: u64 = 10;
const INTERNAL_ERROR: u64 = 11;
const TIMEOUT: u64 = 13;
const ORIGIN_LIBRARY: u64 = 1;
const DELIVERY: u64 = 1;
const EMPTY: u64 = 2;
const TERMINAL: u64 = 3;
const DIAGNOSTIC: u64 = 14;
const CLIENT_STOPPED: u64 = 1;
const CLIENT_FAILED: u64 = 2;
const RETRY_NONE: u64 = 1;
const RETRY_PASSIVE: u64 = 2;
const LEAVE_NOT_REQUIRED: u64 = 1;
const CLEANUP_COMPLETE: u64 = 1;
const CLEANUP_INCOMPLETE: u64 = 2;
/// The description's instance allocation.
const INSTANCE_BYTES: u64 = 1024 * 1024;
/// What `client_bytes` must cover with `request_bytes` 4096, `event_bytes`
/// 65536 and `wire_frame_bytes` 16384: the instance and those queues and
/// one received frame (#99).
const QUEUED: u64 = INSTANCE_BYTES + 4096 + 65536 + 16384;
const PATH_MAX: u64 = nix::libc::PATH_MAX as u64;

/// The documented default `monitor.limits` values the host's startup uses.
fn default_limits() -> Value {
    json!({
        "client_bytes": 67_108_864,
        "request_bytes": 262_144,
        "event_bytes": 1_048_576,
        "progress_bytes": 65_536,
        "drain_payload_bytes": 65_536,
        "request_records": 64,
        "event_records": 1024,
        "progress_records": 32,
        "deliveries": 8,
        "operations": 16,
        "chunk_bytes": 65_536,
        "drain_records": 64,
        "wire_frame_bytes": 1_048_576,
        "metadata_record_bytes": 16_384,
        "title_bytes": 4096,
        "notification_title_bytes": 4096,
        "notification_body_bytes": 8192,
        "max_workers": 2,
        "operation_ms": 5000,
        "kill_ms": 10_000,
        "restoration_stall_ms": 5000,
        "restoration_total_ms": 60_000,
        "delivery_stall_ms": 5000,
        "leave_ms": 5000,
        "cleanup_ms": 10_000,
        "start_ms": 10_000,
        "reserved": 0,
    })
}

/// A directory for one scenario's instance paths and logs.
fn root(package: &Package) -> PathBuf {
    let root = package.isolation.home().join("instances");
    fs::create_dir_all(root.join("logs")).unwrap();
    root
}

fn input(root: &Path, fields: Value) -> Value {
    let mut input = json!({ "root": root.to_str().unwrap() });
    input
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    input
}

/// A successful call: code `CM1_SUCCESS`, no origin, empty error buffers.
fn assert_success(call: &Value) {
    let empty = json!({ "null": true, "length": 0 });
    assert_eq!(
        call,
        &json!({
            "code": SUCCESS,
            "reserved": 0,
            "origin": 0,
            "error_reserved": 0,
            "error_code": empty,
            "message": empty,
        }),
        "{call:#}"
    );
}

/// An explicit library failure with its stable error code and a message.
fn assert_failure(call: &Value, code: u64, error_code: &str) {
    assert_eq!(call["code"], code, "{call:#}");
    assert_eq!(call["reserved"], 0, "{call:#}");
    assert_eq!(call["origin"], ORIGIN_LIBRARY, "{call:#}");
    assert_eq!(call["error_reserved"], 0, "{call:#}");
    assert_eq!(call["error_code"], error_code, "{call:#}");
    assert!(!call["message"].as_str().unwrap().is_empty(), "{call:#}");
}

/// Terminal evidence of a never-opened instance that was shut down: stopped,
/// no retry, Leave not required, nothing detached, every connection closed.
fn stopped(generation: u64) -> Value {
    let empty = json!({ "null": true, "length": 0 });
    json!({
        "generation": generation,
        "client_outcome": CLIENT_STOPPED,
        "retry": RETRY_NONE,
        "leave": LEAVE_NOT_REQUIRED,
        "attachment_detached": 0,
        "connection_closed": 1,
        "reserved": [0, 0],
        "error": { "origin": 0, "reserved": 0, "code": empty, "message": empty },
    })
}

/// Terminal evidence of a never-opened instance that failed with a contained
/// panic: failed with `internal_error`, retried as `retry` says.
fn assert_failed(terminal: &Value, generation: u64, retry: u64) {
    assert_eq!(terminal["generation"], generation, "{terminal:#}");
    assert_eq!(terminal["client_outcome"], CLIENT_FAILED, "{terminal:#}");
    assert_eq!(terminal["retry"], retry, "{terminal:#}");
    assert_eq!(terminal["leave"], LEAVE_NOT_REQUIRED, "{terminal:#}");
    assert_eq!(terminal["attachment_detached"], 0, "{terminal:#}");
    assert_eq!(terminal["connection_closed"], 1, "{terminal:#}");
    assert_eq!(terminal["reserved"], json!([0, 0]), "{terminal:#}");
    let error = &terminal["error"];
    assert_eq!(error["origin"], ORIGIN_LIBRARY, "{terminal:#}");
    assert_eq!(error["reserved"], 0, "{terminal:#}");
    assert_eq!(error["code"], "internal_error", "{terminal:#}");
    assert!(
        !error["message"].as_str().unwrap().is_empty(),
        "{terminal:#}"
    );
}

/// A drain's call and observation, from the host's `[call, observed]`.
fn drained(pair: &Value) -> &Value {
    assert_success(&pair[0]);
    &pair[1]
}

fn assert_empty(drained: &Value) {
    assert_eq!(
        drained,
        &json!({
            "kind": EMPTY,
            "reserved": 0,
            "delivery_null": true,
            "records_null": true,
            "count": 0,
            "terminal_null": true,
        }),
        "{drained:#}"
    );
}

/// Terminal evidence, alone: no delivery and no records.
fn terminal_of(drained: &Value) -> &Value {
    assert_eq!(drained["kind"], TERMINAL, "{drained:#}");
    assert_eq!(drained["reserved"], 0, "{drained:#}");
    assert_eq!(drained["delivery_null"], true, "{drained:#}");
    assert_eq!(drained["records_null"], true, "{drained:#}");
    assert_eq!(drained["count"], 0, "{drained:#}");
    assert_eq!(drained["terminal_null"], false, "{drained:#}");
    &drained["terminal"]
}

/// One delivery holding the failure's library diagnostic.
fn assert_diagnostic(drained: &Value, generation: u64) {
    assert_eq!(drained["kind"], DELIVERY, "{drained:#}");
    assert_eq!(drained["reserved"], 0, "{drained:#}");
    assert_eq!(drained["delivery_null"], false, "{drained:#}");
    assert_eq!(drained["terminal_null"], true, "{drained:#}");
    assert_eq!(drained["count"], 1, "{drained:#}");
    let record = &drained["records"][0];
    assert_eq!(record["tag"], DIAGNOSTIC, "{drained:#}");
    assert_eq!(record["reserved"], 0, "{drained:#}");
    assert_eq!(record["generation"], generation, "{drained:#}");
    let diagnostic = &record["diagnostic"];
    assert_eq!(diagnostic["origin"], ORIGIN_LIBRARY, "{drained:#}");
    assert_eq!(diagnostic["reserved"], 0, "{drained:#}");
    assert_eq!(diagnostic["code"], "internal_error", "{drained:#}");
    assert!(!diagnostic["message"].as_str().unwrap().is_empty());
}

/// The drains the host made until terminal evidence: each delivery and its
/// release, then the terminal evidence.
fn drains_to_terminal(drains: &Value) -> (Vec<&Value>, &Value) {
    let drains = drains.as_array().unwrap();
    let (last, earlier) = drains.split_last().unwrap();
    assert_success(&last["call"]);
    let mut deliveries = Vec::new();
    for step in earlier {
        if let Some(released) = step.get("release_delivery") {
            assert_success(released.as_array().unwrap().last().unwrap());
        } else {
            assert_success(&step["call"]);
            if step["drained"]["kind"] == DELIVERY {
                deliveries.push(&step["drained"]);
            } else {
                assert_empty(&step["drained"]);
            }
        }
    }
    (deliveries, terminal_of(&last["drained"]))
}

/// The ledger: `instances` instances, with their handles, and `deliveries`
/// deliveries were each released through its own library's matching call,
/// and none is outstanding.
fn assert_all_released(ledger: &Value, instances: usize, deliveries: usize) {
    assert_eq!(ledger["outstanding"], 0, "{ledger:#}");
    let objects = ledger["objects"].as_array().unwrap();
    for (kind, by, expected) in [
        ("instance", "destroy", instances),
        ("communication", "release_communication", instances),
        ("control", "release_control", instances),
        ("delivery", "release_delivery", deliveries),
    ] {
        let released: Vec<_> = objects
            .iter()
            .filter(|object| object["kind"] == kind)
            .collect();
        assert_eq!(released.len(), expected, "{kind}: {ledger:#}");
        assert!(
            released.iter().all(|object| object["released_by"] == by),
            "{ledger:#}"
        );
    }
}

/// LIB-03 Library (create returns all three handles; the caller's startup
/// memory is scrambled and unmapped at once), LIB-04 Library (destroy busy
/// while run or handles are outstanding; terminal evidence lives until
/// destroy; the descriptor stays borrowed and is closed by destroy; every
/// object is released through the library) and
/// LIB-05 Library (create, run and destroy on the owner thread, shutdown,
/// drain and handle release elsewhere, then join; terminal evidence and the
/// worker-cleanup report stay distinct), plus explicit rejection of run and
/// destroy on the wrong thread and of a repeated run: create, run, shut
/// down, drain to terminal evidence, release both handles, destroy, join.
#[test]
fn installed_library_instance_runs_create_run_shutdown_drain_release_destroy_join() {
    let package = Package::new();
    let root = root(&package);
    let report = scenario(
        &package,
        "lifecycle",
        &input(&root, json!({ "startup": { "generation": 7 } })),
        None,
    );
    let create = &report["create"];
    assert_success(&create["call"]);
    assert_eq!(create["output"], "modified");
    assert_eq!(create["effective_limits"], default_limits());
    assert_failure(&report["run_wrong_thread"][0], WRONG_THREAD, "wrong_thread");
    assert_eq!(report["run_wrong_thread"][1], json!({ "output": "zeroed" }));
    assert_failure(
        &report["destroy_wrong_thread"],
        WRONG_THREAD,
        "wrong_thread",
    );
    assert_failure(&report["destroy_before_run"], BUSY, "busy");
    assert_success(&report["notification"]);
    assert_eq!(report["readable_after_create"], false);
    assert_empty(drained(&report["drain_before_shutdown"]));
    assert_failure(
        &report["release_communication_before_shutdown"],
        BUSY,
        "busy",
    );
    assert_failure(&report["release_control_before_shutdown"], BUSY, "busy");
    assert_success(&report["shutdown"]);
    assert_success(&report["shutdown_again"]);
    assert_eq!(report["readable_after_shutdown"], true);
    let (deliveries, terminal) = drains_to_terminal(&report["drains"]);
    assert!(deliveries.is_empty());
    assert_eq!(terminal, &stopped(7));
    let repeated = drained(&report["drain_after_terminal"]);
    assert_eq!(terminal_of(repeated), &stopped(7));
    assert_eq!(report["readable_after_terminal"], true);
    let owner = &report["owner"];
    assert_success(&owner["run"][0]);
    let run = &owner["run"][1];
    assert_eq!(run["workers_cleanup"], CLEANUP_COMPLETE, "{run:#}");
    assert_eq!(run["reserved"], 0);
    assert_eq!(run["terminal"], stopped(7));
    assert_failure(&owner["run_again"][0], CLOSED, "closed");
    assert_eq!(owner["run_again"][1], json!({ "output": "zeroed" }));
    assert_failure(&owner["destroy_before_release"], BUSY, "busy");
    assert_success(&report["release_communication"]);
    assert_success(&report["release_control"]);
    // Terminal evidence lives until destroy, past both handle releases.
    assert_eq!(terminal_of(&report["terminal_before_destroy"]), &stopped(7));
    assert_success(&report["destroy"]);
    assert_eq!(report["descriptor"]["open"], true);
    assert_eq!(report["descriptor_after_destroy"]["open"], false);
    assert_eq!(report["joined"], true);
    assert_all_released(&report["ledger"], 1, 0);
    let timeline = report["timeline"].as_array().unwrap();
    let calls = |thread: &str| -> Vec<(&str, u64)> {
        timeline
            .iter()
            .filter(|step| step["thread"] == thread)
            .map(|step| {
                (
                    step["call"].as_str().unwrap(),
                    step["code"].as_u64().unwrap(),
                )
            })
            .collect()
    };
    assert_eq!(
        calls("owner"),
        [
            ("create", SUCCESS),
            ("destroy", BUSY),
            ("run", SUCCESS),
            ("run", CLOSED),
            ("destroy", BUSY),
            ("destroy", SUCCESS),
        ]
    );
    assert_eq!(
        calls("main"),
        [
            ("run", WRONG_THREAD),
            ("destroy", WRONG_THREAD),
            ("notification", SUCCESS),
            ("snapshot", SUCCESS),
            ("drain", SUCCESS),
            ("release_communication", BUSY),
            ("release_control", BUSY),
            ("shutdown", SUCCESS),
            ("shutdown", SUCCESS),
            ("drain", SUCCESS),
            ("drain", SUCCESS),
            ("snapshot", SUCCESS),
            ("release_communication", SUCCESS),
            ("release_control", SUCCESS),
        ]
    );
    let sequence = |thread: &str, call: &str, code: u64| -> Vec<u64> {
        timeline
            .iter()
            .filter(|step| step["thread"] == thread && step["call"] == call && step["code"] == code)
            .map(|step| step["seq"].as_u64().unwrap())
            .collect()
    };
    // Only the host's own synchronization orders the two threads' records.
    let run = sequence("owner", "run", SUCCESS)[0];
    assert!(
        run < sequence("main", "snapshot", SUCCESS)[1],
        "joined to the run's return"
    );
    let destroyed = sequence("owner", "destroy", SUCCESS)[0];
    assert!(sequence("main", "release_control", SUCCESS)[0] < destroyed);
    assert!(sequence("main", "release_communication", SUCCESS)[0] < destroyed);
    package.assert_clean();
}

/// One create case per entry, each with its expected code and error code.
fn creates(package: &Package, root: &Path, cases: &[(&str, Value, u64, &str)]) -> Value {
    let cases_input: Vec<_> = cases.iter().map(|(_, case, _, _)| case.clone()).collect();
    let report = scenario(
        package,
        "create",
        &input(root, json!({ "cases": cases_input })),
        None,
    );
    for ((name, _, code, error_code), observed) in
        cases.iter().zip(report["cases"].as_array().unwrap())
    {
        if *code == SUCCESS {
            assert_success(&observed["call"]);
            let cleanup = &observed["cleanup"];
            for step in [
                "shutdown",
                "release_communication",
                "release_control",
                "destroy",
            ] {
                assert_success(&cleanup[step]);
            }
        } else {
            assert_failure(&observed["call"], *code, error_code);
            if *name != "null output" {
                assert_eq!(observed["output"], "zeroed", "{name}: {observed:#}");
            }
            assert!(observed.get("cleanup").is_none(), "{name}: no handles");
        }
        assert_eq!(
            observed["descriptors_unchanged"], true,
            "{name}: {observed:#}"
        );
        assert_eq!(observed["joined"], true, "{name}");
    }
    report
}

fn startup(overrides: Value) -> Value {
    json!({ "startup": overrides })
}

fn path(bytes: Value) -> Value {
    json!({ "bytes": bytes })
}

/// LIB-03 Library (a failed create returns no handles and leaves nothing
/// behind) and the mismatched-release rejection: null arguments, the
/// expected release, the generation and the native paths. A path keeps
/// non-UTF-8 bytes and may be `/` alone, but must be absolute, without NUL,
/// in the native Unix encoding and shorter than `PATH_MAX`.
#[test]
fn installed_library_create_rejects_invalid_identity_and_paths_without_handles() {
    let package = Package::new();
    let root = root(&package);
    let long = |length: u64| json!({ "prefix": "/", "fill": "a", "length": length });
    let mut cases = vec![
        (
            "null startup",
            json!({ "null": "startup" }),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "null output",
            json!({ "null": "output" }),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "another release",
            startup(json!({ "expected_release": "9.9.9" })),
            RELEASE_MISMATCH,
            "release_mismatch",
        ),
        (
            "empty release",
            startup(json!({ "expected_release": "" })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "non-UTF-8 release",
            startup(json!({ "expected_release": { "hex": "302e31ff" } })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "null release",
            startup(json!({ "expected_release": { "null": 5 } })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "zero generation",
            startup(json!({ "generation": 0 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        ("valid", startup(json!({})), SUCCESS, ""),
    ];
    for field in ["metadata_path", "home_path", "runtime_path"] {
        for (case, value, code) in [
            (
                "relative",
                path(json!("instances/session")),
                INVALID_ARGUMENT,
            ),
            ("empty", path(json!("")), INVALID_ARGUMENT),
            (
                "dangling empty",
                path(json!({ "dangling": true })),
                INVALID_ARGUMENT,
            ),
            ("null", path(json!({ "null": 4 })), INVALID_ARGUMENT),
            (
                "NUL",
                path(json!({ "hex": "2f61002f62" })),
                INVALID_ARGUMENT,
            ),
            ("encoding", json!({ "encoding": 2 }), INVALID_ARGUMENT),
            ("reserved", json!({ "reserved": 1 }), INVALID_ARGUMENT),
            ("PATH_MAX bytes", path(long(PATH_MAX)), INVALID_ARGUMENT),
            ("PATH_MAX - 1 bytes", path(long(PATH_MAX - 1)), SUCCESS),
            ("root", path(json!("/")), SUCCESS),
            (
                "non-UTF-8",
                path(json!({ "hex": "2f636166c3a9ff" })),
                SUCCESS,
            ),
        ] {
            let name = Box::leak(format!("{field}: {case}").into_boxed_str());
            let error_code = if code == SUCCESS {
                ""
            } else {
                "invalid_argument"
            };
            cases.push((name, startup(json!({ field: value })), code, error_code));
        }
    }
    creates(&package, &root, &cases);
    package.assert_clean();
}

/// LIB-03 Library: client keys and diagnostics are validated before
/// anything is created. A key is enabled with a control byte or disabled
/// with zero; take-control is never ESC and never the escape key. The log
/// filter must be nonempty CLIMON2_LOG grammar even without a log file; a
/// log path that cannot be created as a new file rejects the create and
/// leaves no descriptor behind.
#[test]
fn installed_library_create_rejects_invalid_settings_and_diagnostics_without_handles() {
    let package = Package::new();
    let root = root(&package);
    let taken = root.join("logs/taken.log");
    fs::write(&taken, "").unwrap();
    let settings = |fields: Value| startup(json!({ "settings": fields }));
    let log = |fields: Value| startup(json!({ "diagnostics": { "log_path": fields } }));
    let filter = |value: Value| startup(json!({ "diagnostics": { "filter": value } }));
    let cases = [
        (
            "both keys disabled",
            settings(
                json!({ "escape_enabled": 0, "escape_byte": 0, "take_control_enabled": 0, "take_control_byte": 0 }),
            ),
            SUCCESS,
            "",
        ),
        (
            "escape flag 2",
            settings(json!({ "escape_enabled": 2 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "take-control flag 2",
            settings(json!({ "take_control_enabled": 2 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "disabled escape with a byte",
            settings(json!({ "escape_enabled": 0, "escape_byte": 0x1d })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "disabled take-control with a byte",
            settings(json!({ "take_control_enabled": 0 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "escape beyond C0",
            settings(json!({ "escape_byte": 0x20 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "take-control ESC",
            settings(json!({ "take_control_byte": 27 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "same key twice",
            settings(json!({ "take_control_byte": 0x1d })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "settings reserved",
            settings(json!({ "reserved": 1 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "log presence 2",
            log(json!({ "present": 2 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "log reserved",
            log(json!({ "reserved": 1 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "relative log path",
            log(json!({ "present": 1, "value": { "bytes": "logs/a.log" } })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "existing log file",
            log(json!({ "present": 1, "value": { "bytes": taken.to_str().unwrap() } })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "missing log directory",
            log(
                json!({ "present": 1, "value": { "bytes": root.join("missing/a.log").to_str().unwrap() } }),
            ),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "new log file",
            log(
                json!({ "present": 1, "value": { "bytes": root.join("logs/new.log").to_str().unwrap() } }),
            ),
            SUCCESS,
            "",
        ),
        (
            "empty filter",
            filter(json!("")),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "dangling empty filter",
            filter(json!({ "dangling": true })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "null filter",
            filter(json!({ "null": 4 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "non-UTF-8 filter",
            filter(json!({ "hex": "696e666fff" })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "invalid filter",
            filter(json!("climon2=loud")),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "one-directive filter",
            filter(json!("climon2_client=trace,warn")),
            SUCCESS,
            "",
        ),
    ];
    creates(&package, &root, &cases);
    assert_eq!(
        fs::read(&taken).unwrap(),
        b"",
        "an existing file is never written"
    );
    package.assert_clean();
}

/// LIB-03 and LIM-01 Library: limits are effective values the release can
/// honour, or `CM1_UNSUPPORTED_LIMIT`, never silently raised or lowered: every limit
/// but `max_workers` must be nonzero, `client_bytes` must cover the
/// described instance allocation, exactly at its bound, and `max_workers`
/// may be zero, since the release needs no workers (#1222), and `drain_payload_bytes` must hold a whole
/// record of `metadata_record_bytes`, at that bound too (owner decision 4 on
/// #93: no delivery ever holds one oversized record), and a whole Display of
/// `chunk_bytes`, at that bound too (#94). The progress reserve, in bytes
/// and records, is reserved inside the event allowance and leaves room for
/// ordinary records: one under it is accepted, equal to it refused; and
/// `client_bytes` must cover the instance allocation, `request_bytes`,
/// `event_bytes` and one `wire_frame_bytes` frame, accepted at their sum and
/// refused one under (LIM-01, #99). With no descriptor
/// left for the notification descriptor and the waker, or for the log file
/// after them, create fails with `CM1_RESOURCE_LIMIT`, no handles and no log
/// file; one more descriptor is enough.
#[test]
fn installed_library_create_rejects_limits_it_cannot_honour_and_exhausted_descriptors() {
    let package = Package::new();
    let root = root(&package);
    let limits = |fields: Value| startup(json!({ "limits": fields }));
    let unopened = root.join("logs/unopened.log");
    let opened = root.join("logs/opened.log");
    let logging = |log: &Path, free: u64| {
        json!({
            "free_descriptors": free,
            "startup": { "diagnostics": { "log_path": {
                "present": 1, "value": path(json!(log.to_str().unwrap())),
            } } },
        })
    };
    let mut cases = vec![
        (
            "limits reserved",
            limits(json!({ "reserved": 1 })),
            INVALID_ARGUMENT,
            "invalid_argument",
        ),
        (
            "client_bytes below the instance",
            limits(json!({ "client_bytes": INSTANCE_BYTES - 1 })),
            UNSUPPORTED_LIMIT,
            "unsupported_limit",
        ),
        (
            "client_bytes one under the instance and its queues",
            limits(json!({ "client_bytes": QUEUED - 1, "request_bytes": 4096,
                           "event_bytes": 65536, "progress_bytes": 1024,
                           "wire_frame_bytes": 16384 })),
            UNSUPPORTED_LIMIT,
            "unsupported_limit",
        ),
        (
            "client_bytes at the instance and its queues",
            limits(json!({ "client_bytes": QUEUED, "request_bytes": 4096,
                           "event_bytes": 65536, "progress_bytes": 1024,
                           "wire_frame_bytes": 16384 })),
            SUCCESS,
            "",
        ),
        (
            "max_workers zero",
            limits(json!({ "max_workers": 0 })),
            SUCCESS,
            "",
        ),
        (
            "drain_payload_bytes below metadata_record_bytes",
            limits(json!({ "metadata_record_bytes": 4096, "chunk_bytes": 1024,
                           "drain_payload_bytes": 4095 })),
            UNSUPPORTED_LIMIT,
            "unsupported_limit",
        ),
        (
            "drain_payload_bytes at metadata_record_bytes",
            limits(json!({ "metadata_record_bytes": 4096, "chunk_bytes": 1024,
                           "drain_payload_bytes": 4096 })),
            SUCCESS,
            "",
        ),
        (
            "drain_payload_bytes below chunk_bytes",
            limits(json!({ "metadata_record_bytes": 1024, "chunk_bytes": 4096,
                           "drain_payload_bytes": 4095 })),
            UNSUPPORTED_LIMIT,
            "unsupported_limit",
        ),
        (
            "drain_payload_bytes at chunk_bytes",
            limits(json!({ "metadata_record_bytes": 1024, "chunk_bytes": 4096,
                           "drain_payload_bytes": 4096 })),
            SUCCESS,
            "",
        ),
        (
            "progress_bytes at event_bytes",
            limits(json!({ "event_bytes": 4096, "progress_bytes": 4096 })),
            UNSUPPORTED_LIMIT,
            "unsupported_limit",
        ),
        (
            "progress_bytes one under event_bytes",
            limits(json!({ "event_bytes": 4096, "progress_bytes": 4095 })),
            SUCCESS,
            "",
        ),
        (
            "progress_records at event_records",
            limits(json!({ "event_records": 16, "progress_records": 16 })),
            UNSUPPORTED_LIMIT,
            "unsupported_limit",
        ),
        (
            "progress_records one under event_records",
            limits(json!({ "event_records": 16, "progress_records": 15 })),
            SUCCESS,
            "",
        ),
        (
            "every limit at one",
            limits(json!({
                "request_bytes": 1, "event_bytes": 2, "progress_bytes": 1, "drain_payload_bytes": 1,
                "request_records": 1, "event_records": 2, "progress_records": 1, "deliveries": 1,
                "operations": 1, "chunk_bytes": 1, "drain_records": 1, "wire_frame_bytes": 1,
                "metadata_record_bytes": 1, "title_bytes": 1, "notification_title_bytes": 1,
                "notification_body_bytes": 1, "operation_ms": 1, "kill_ms": 1,
                "restoration_stall_ms": 1, "restoration_total_ms": 1, "delivery_stall_ms": 1,
                "leave_ms": 1, "cleanup_ms": 1, "start_ms": 1,
            })),
            SUCCESS,
            "",
        ),
        (
            "no descriptor left",
            json!({ "free_descriptors": 0, "startup": {} }),
            RESOURCE_LIMIT,
            "resource_limit",
        ),
        (
            "no descriptor left for the log file",
            logging(&unopened, INSTANCE_DESCRIPTORS),
            RESOURCE_LIMIT,
            "resource_limit",
        ),
        (
            "one descriptor left for the log file",
            logging(&opened, INSTANCE_DESCRIPTORS + 1),
            SUCCESS,
            "",
        ),
    ];
    for field in default_limits().as_object().unwrap().keys() {
        if field != "max_workers" && field != "reserved" {
            let name = Box::leak(format!("zero {field}").into_boxed_str());
            cases.push((
                name,
                limits(json!({ field: 0 })),
                UNSUPPORTED_LIMIT,
                "unsupported_limit",
            ));
        }
    }
    let report = creates(&package, &root, &cases);
    assert_eq!(report["cases"].as_array().unwrap().len(), 17 + 25);
    assert!(!unopened.exists(), "a failed create leaves no log file");
    assert!(opened.exists());
    package.assert_clean();
}

/// LIB-03 and LIM-01 Library, Fault (the `worker` hook; #1222): a library
/// that needs one worker refuses a `max_workers` below it and accepts one
/// at it.
#[test]
fn installed_library_create_refuses_fewer_workers_than_it_needs() {
    if archive() {
        return;
    }
    let package = Package::new();
    let root = root(&package);
    let cases = [0, 1].map(|most| startup(json!({ "limits": { "max_workers": most } })));
    let cases = input(&root, json!({ "cases": cases }));
    let report = scenario(&package, "create", &cases, Some("worker"));
    let calls = [0, 1].map(|case| &report["cases"][case]["call"]);
    assert_failure(calls[0], UNSUPPORTED_LIMIT, "unsupported_limit");
    assert_success(calls[1]);
    package.assert_clean();
}

/// Instance `a`'s log file, at a non-UTF-8 path on Linux. macOS file systems
/// refuse names that are not UTF-8 (`EILSEQ`), so there it keeps non-ASCII
/// UTF-8; `a`'s home keeps an invalid byte on both systems.
#[cfg(target_os = "linux")]
const A_LOG: &[u8] = b"logs/a-caf\xc3\xa9-\xff.log";
#[cfg(target_os = "macos")]
const A_LOG: &[u8] = b"logs/a-caf\xc3\xa9.log";

/// LIB-03 Library and Fault (caller startup memory scrambled and unmapped
/// after create; native paths copied losslessly; independent homes,
/// settings, diagnostics and generations; instance-scoped, content-free
/// logs at a non-ASCII log path (not UTF-8 on Linux), filtered by each
/// instance's own grammar). Instance `a` ends while `b` keeps running, then
/// `b` ends. What each instance's allocation counts is proven against the
/// host's own heap count in
/// `installed_library_snapshot_counts_every_allocation_its_instance_holds`.
#[test]
fn installed_library_instances_keep_their_own_copies_paths_settings_and_logs() {
    let package = Package::new();
    let root = root(&package);
    let base = root.to_str().unwrap();
    let a_home = [base.as_bytes(), b"/caf\xc3\xa9/\xff"].concat();
    let b_home = format!("{base}/b-home-longer");
    let a_log = root.join(OsStr::from_bytes(A_LOG));
    let b_log = root.join("logs/b.log");
    let a = json!({
        "generation": 7,
        "home_path": path(json!({ "hex": hex(&a_home) })),
        "metadata_path": path(json!(format!("{base}/a/session.pty"))),
        "runtime_path": path(json!(format!("{base}/a/runtime"))),
        "settings": { "escape_byte": 0x1d, "take_control_byte": 0x14 },
        "diagnostics": {
            "log_path": { "present": 1, "value": path(json!({ "hex": hex(a_log.as_os_str().as_bytes()) })) },
            "filter": "trace",
        },
    });
    let b = json!({
        "generation": 9,
        "home_path": path(json!(b_home)),
        "metadata_path": path(json!(format!("{base}/b/session.pty"))),
        "runtime_path": path(json!(format!("{base}/b/runtime"))),
        "settings": { "escape_enabled": 0, "escape_byte": 0, "take_control_byte": 0x01 },
        "diagnostics": {
            "log_path": { "present": 1, "value": path(json!(b_log.to_str().unwrap())) },
            "filter": "info",
        },
    });
    let report = scenario(
        &package,
        "independence",
        &input(&root, json!({ "a": a, "b": b })),
        None,
    );
    assert_success(&report["create_a"]["call"]);
    assert_success(&report["create_b"]["call"]);
    let (snapshot_a, snapshot_b) = (&report["snapshot_a"][1], &report["snapshot_b"][1]);
    for snapshot in [snapshot_a, snapshot_b] {
        // The notification descriptors and the log file.
        assert_eq!(
            snapshot["descriptors"],
            INSTANCE_DESCRIPTORS + 1,
            "{snapshot}"
        );
        assert_eq!(
            snapshot["peak_descriptors"],
            INSTANCE_DESCRIPTORS + 1,
            "{snapshot}"
        );
    }
    let (_, terminal_a) = drains_to_terminal(&report["drains_a"]);
    assert_eq!(terminal_a, &stopped(7));
    assert_success(&report["run_a"][0]);
    assert_empty(drained(&report["drain_b_while_a_ended"]));
    assert_success(&report["snapshot_b_while_a_ended"][0]);
    let (_, terminal_b) = drains_to_terminal(&report["drains_b"]);
    assert_eq!(terminal_b, &stopped(9));
    assert_success(&report["run_b"][0]);
    for instance in ["release_a", "release_b"] {
        for step in ["release_communication", "release_control", "destroy"] {
            assert_success(&report[instance][step]);
        }
    }
    assert_eq!(report["joined"], json!([true, true]));
    assert_all_released(&report["ledger"], 2, 0);
    let a_lines = log_lines(&a_log);
    let b_lines = log_lines(&b_log);
    let home = format!("home=\"{base}/caf\u{e9}/\\xFF\"");
    let running = a_lines
        .iter()
        .find(|line| line.contains("client instance running"));
    let running = running.unwrap_or_else(|| panic!("{a_lines:#?}"));
    assert!(running.contains(" DEBUG "), "{running}");
    assert!(running.contains(&home), "{running}");
    assert!(
        running.contains(&format!("metadata=\"{base}/a/session.pty\"")),
        "{running}"
    );
    assert!(
        running.contains(&format!("runtime=\"{base}/a/runtime\"")),
        "{running}"
    );
    assert!(
        running.contains("escape=Some(29) take_control=Some(20)"),
        "{running}"
    );
    assert!(
        b_lines.iter().all(|line| !line.contains(" DEBUG ")),
        "{b_lines:#?}"
    );
    assert!(
        b_lines.iter().any(|line| line.contains(" INFO ")),
        "{b_lines:#?}"
    );
    assert!(
        a_lines.iter().all(|line| line.contains("generation=7")),
        "{a_lines:#?}"
    );
    assert!(
        b_lines.iter().all(|line| line.contains("generation=9")),
        "{b_lines:#?}"
    );
    package.assert_clean();
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Every record of an instance log, each a lifecycle fact and never content.
fn log_lines(path: &Path) -> Vec<String> {
    let text = fs::read_to_string(path).unwrap();
    let messages = [
        "client instance created",
        "client instance running",
        "client instance shutdown requested",
        "client instance terminal evidence published",
        "client instance worker cleanup complete",
        "client instance destroyed",
        "client instance failed",
        "client library contained a panic",
    ];
    let lines: Vec<String> = text.lines().map(str::to_owned).collect();
    assert!(!lines.is_empty(), "{path:?}");
    for line in &lines {
        assert!(
            messages.iter().any(|message| line.contains(message)),
            "{line}"
        );
    }
    lines
}

/// The `fault` scenario with `CLIMON2_LIBRARY_FAULT=panic:<calls>` and
/// generation 5, or `None` in the no-hooks release archive.
fn fault(package: &Package, calls: &str, limits: Value) -> Option<Value> {
    if archive() {
        return None;
    }
    let root = root(package);
    let input = input(
        &root,
        json!({ "startup": { "generation": 5, "limits": limits } }),
    );
    Some(scenario(
        package,
        "fault",
        &input,
        Some(&format!("panic:{calls}")),
    ))
}

/// A call's attempts: the injected panic's explicit failure, then the retry.
fn twice(attempts: &Value) -> (&Value, &Value) {
    let attempts = attempts.as_array().unwrap();
    assert_eq!(attempts.len(), 2, "{attempts:#?}");
    (&attempts[0], &attempts[1])
}

fn once(attempts: &Value) -> &Value {
    let attempts = attempts.as_array().unwrap();
    assert_eq!(attempts.len(), 1, "{attempts:#?}");
    &attempts[0]
}

/// The instance ended without a failure: its run completed, its stream holds
/// only stopped terminal evidence, and everything was released.
fn assert_unaffected(report: &Value) {
    let (deliveries, terminal) = drains_to_terminal(&report["drains"]);
    assert!(deliveries.is_empty(), "{report:#}");
    assert_eq!(terminal, &stopped(5));
    assert_success(&report["owner"]["run"][0]);
    assert_eq!(report["owner"]["run"][1]["terminal"], stopped(5));
    assert_eq!(report["joined"], true);
    assert_all_released(&report["ledger"], 1, 0);
}

/// LIB-05 Fault: a panic injected at the bootstrap or at `create` returns an
/// explicit `CM1_INTERNAL_ERROR` without unwinding (the host survives,
/// nothing reaches its standard error), with cleared output and no handles;
/// the retry succeeds, and no instance is affected. The shared loader makes
/// the first bootstrap call: it refuses the load as a recoverable bootstrap
/// failure only because the bootstrap cleared its output (an uncleared one is
/// a malformed description, owner decision on #84), and the host's second
/// load succeeds.
#[test]
fn installed_library_contains_a_panic_at_the_bootstrap_or_create() {
    let package = Package::new();
    let Some(report) = fault(&package, "bootstrap", json!({})) else {
        return;
    };
    let (refused, retried) = twice(&report["bootstrap"]);
    assert_eq!(
        refused["error"]["failure"], "BootstrapFailure",
        "{report:#}"
    );
    assert_eq!(retried, &json!({ "status": SUCCESS, "output": "set" }));
    assert_unaffected(&report);
    let report = fault(&package, "create", json!({})).unwrap();
    let (failed, retried) = twice(&report["create"]);
    assert_failure(&failed["call"], INTERNAL_ERROR, "internal_error");
    assert_eq!(failed["output"], "zeroed");
    assert_success(&retried["call"]);
    assert_unaffected(&report);
    package.assert_clean();
}

/// How a call's injected panic shows.
enum Failed {
    /// The failed attempt's output, cleared; the retry succeeds.
    Output(Value),
    /// The failed attempt alone; the retry succeeds.
    Call,
    /// `run`, on the owner thread: never retried, and a second run is closed.
    Run,
    /// `submit`: the retry, of a zeroed request, is rejected as malformed.
    Rejected,
}

/// One call's expectations when a panic is injected at it.
struct Panicked {
    call: &'static str,
    failed: Failed,
    /// Whether the diagnostic raised the descriptor before the first drain.
    readable_before_drain: bool,
    /// Whether the first drain, before `run`, delivers the diagnostic (else
    /// the drains to terminal evidence do).
    delivered_before_run: bool,
    retry: u64,
}

/// LIB-05 Fault, LIB-04 Fault and REC-01 Fault (a contained panic calls
/// for passive retry): a panic injected while an instance is in
/// use (at `submit`, `notification`, `snapshot`, `drain`, `shutdown` or
/// `run`) returns an explicit `CM1_INTERNAL_ERROR` with cleared output (run
/// still reports its cleanup and terminal evidence) and stops the instance
/// (the scenario's retried `submit`, of a zeroed and so malformed request,
/// is then rejected as malformed): a library diagnostic is queued and
/// raises the descriptor until drained.
/// Terminal evidence follows it, failed with `internal_error`, retried
/// passively, or not at all when the panic is in `shutdown` or follows it
/// (the fault at `run` follows `shutdown`). A delivery held past terminal
/// evidence stays unchanged until released, and alone keeps the
/// communication handle, and so destroy, busy. The instance is still
/// cleaned up and joined.
#[test]
fn installed_library_contains_a_panic_in_a_running_instance_and_stops_it() {
    let package = Package::new();
    let zeroed = || Failed::Output(json!({ "output": "zeroed" }));
    let cases = [
        Panicked {
            call: "submit",
            failed: Failed::Rejected,
            readable_before_drain: true,
            delivered_before_run: true,
            retry: RETRY_PASSIVE,
        },
        Panicked {
            call: "notification",
            failed: Failed::Output(json!(-1)),
            readable_before_drain: true,
            delivered_before_run: true,
            retry: RETRY_PASSIVE,
        },
        Panicked {
            call: "snapshot",
            failed: zeroed(),
            readable_before_drain: true,
            delivered_before_run: true,
            retry: RETRY_PASSIVE,
        },
        Panicked {
            call: "drain",
            failed: zeroed(),
            readable_before_drain: false,
            delivered_before_run: true,
            retry: RETRY_PASSIVE,
        },
        Panicked {
            call: "shutdown",
            failed: Failed::Call,
            readable_before_drain: false,
            delivered_before_run: false,
            retry: RETRY_NONE,
        },
        Panicked {
            call: "run",
            failed: Failed::Run,
            readable_before_drain: false,
            delivered_before_run: false,
            retry: RETRY_NONE,
        },
    ];
    for case in cases {
        let call = case.call;
        let Some(report) = fault(&package, call, json!({})) else {
            return;
        };
        let run = &report["owner"]["run"];
        match &case.failed {
            Failed::Output(cleared) => {
                let (failed, retried) = twice(&report[call]);
                assert_failure(&failed[0], INTERNAL_ERROR, "internal_error");
                assert_eq!(&failed[1], cleared, "{call}");
                assert_success(&retried[0]);
                assert_success(&run[0]);
            }
            Failed::Call => {
                let (failed, retried) = twice(&report[call]);
                assert_failure(failed, INTERNAL_ERROR, "internal_error");
                assert_success(retried);
                assert_success(&run[0]);
            }
            Failed::Rejected => {
                let (failed, retried) = twice(&report[call]);
                assert_failure(failed, INTERNAL_ERROR, "internal_error");
                assert_failure(retried, INVALID_ARGUMENT, "invalid_argument");
                assert_success(&run[0]);
            }
            Failed::Run => assert_failure(&run[0], INTERNAL_ERROR, "internal_error"),
        }
        assert_eq!(
            report["readable_before_drain"], case.readable_before_drain,
            "{call}"
        );
        let drained_early = report["drain"].as_array().unwrap().last().unwrap();
        if case.delivered_before_run {
            assert_diagnostic(drained(drained_early), 5);
            assert_eq!(
                report["readable_before_run"], false,
                "{call}: cleared once drained"
            );
            assert_failure(&report["release_communication_with_delivery"], BUSY, "busy");
            assert_failure(&report["destroy_with_delivery"], BUSY, "busy");
            // The delivery's records live, unchanged, until its release.
            assert_eq!(&report["delivery_before_release"], &drained_early[1]);
            assert_success(once(&report["release_delivery"]));
        } else {
            assert_empty(drained(drained_early));
        }
        let (deliveries, terminal) = drains_to_terminal(&report["drains"]);
        assert_eq!(
            deliveries.len(),
            usize::from(!case.delivered_before_run),
            "{call}: {report:#}"
        );
        for delivery in deliveries {
            assert_diagnostic(delivery, 5);
        }
        assert_failed(terminal, 5, case.retry);
        assert_eq!(run[1]["workers_cleanup"], CLEANUP_COMPLETE);
        assert_eq!(&run[1]["terminal"], terminal);
        assert_failure(&report["owner"]["run_again"][0], CLOSED, "closed");
        assert_success(once(&report["release_control"]));
        let again = drained(&report["drain_after_release_control"]);
        assert_eq!(terminal_of(again), terminal, "{call}");
        assert_success(once(&report["release_communication"]));
        assert_success(once(&report["destroy"]));
        assert_eq!(report["joined"], true);
        assert_all_released(&report["ledger"], 1, 1);
    }
    package.assert_clean();
}

/// LIB-04 Fault and LIB-05 Fault: a panic injected while releasing a
/// delivery, a handle, or the instance fails that call explicitly and leaves
/// the object valid and owned: the retry releases it. After terminal
/// evidence the panic changes nothing else: no new record appears and the
/// evidence is unchanged.
#[test]
fn installed_library_contains_a_panic_in_a_release_and_keeps_the_object() {
    let package = Package::new();
    let Some(report) = fault(&package, "snapshot,release_delivery", json!({})) else {
        return;
    };
    let (failed, retried) = twice(&report["release_delivery"]);
    assert_failure(failed, INTERNAL_ERROR, "internal_error");
    assert_success(retried);
    assert_all_released(&report["ledger"], 1, 1);
    for call in ["release_communication", "release_control", "destroy"] {
        let report = fault(&package, call, json!({})).unwrap();
        let (failed, retried) = twice(&report[call]);
        assert_failure(failed, INTERNAL_ERROR, "internal_error");
        assert_success(retried);
        assert_unaffected(&report);
        let after = drained(&report["drain_after_release_control"]);
        assert_eq!(terminal_of(after), &stopped(5), "{call}");
    }
    package.assert_clean();
}

/// LIB-04 Fault: a failure diagnostic is best effort. It is queued only when
/// one record's charge (its `cm1_record` and the library's own copy) fits
/// the instance's `event_bytes` (exactly at the limit), and
/// otherwise dropped while terminal evidence keeps the error (one byte
/// under).
#[test]
fn installed_library_queues_the_failure_diagnostic_only_within_event_bytes() {
    let package = Package::new();
    for (event_bytes, queued) in [(CHARGE, true), (CHARGE - 1, false)] {
        let limits = json!({ "event_bytes": event_bytes, "progress_bytes": 1 });
        let Some(report) = fault(&package, "snapshot", limits) else {
            return;
        };
        let drained_early = drained(report["drain"].as_array().unwrap().last().unwrap());
        if queued {
            assert_diagnostic(drained_early, 5);
        } else {
            assert_empty(drained_early);
        }
        let (deliveries, terminal) = drains_to_terminal(&report["drains"]);
        assert!(deliveries.is_empty());
        assert_failed(terminal, 5, RETRY_PASSIVE);
    }
    package.assert_clean();
}

/// LIB-04 Fault (allocator pairing through the owning library): a drained
/// delivery stays charged, by record, bytes, delivery and allocation, until
/// released through the library; the release returns every measurement to
/// its earlier value, and exactly the allocation the delivering drain
/// charged, at least both copies of its record (owner decision 4 on #93), and
/// only the peaks remember it.
#[test]
fn installed_library_charges_a_delivery_until_it_is_released() {
    let package = Package::new();
    let Some(report) = fault(&package, "drain", json!({})) else {
        return;
    };
    let before = &once(&report["snapshot"])[1];
    let during = &report["snapshot_with_delivery"][1];
    assert_eq!(
        report["snapshot_after_run"][1]["deliveries"], 1,
        "still charged after terminal evidence"
    );
    let after = &report["snapshot_after_release"][1];
    assert_eq!(before["event_records"], 0);
    assert_eq!(before["deliveries"], 0);
    assert_eq!(during["event_records"], 1, "{during}");
    assert_eq!(during["event_bytes"], CHARGE, "{during}");
    assert_eq!(during["deliveries"], 1, "{during}");
    assert_eq!(during["records_drained"], 1, "{during}");
    assert_eq!(during["deliveries_released"], 0, "{during}");
    let allocation = |metrics: &Value| metrics["allocation_bytes"].as_u64().unwrap();
    let peak = |metrics: &Value| metrics["peak_allocation_bytes"].as_u64().unwrap();
    assert!(allocation(during) > allocation(before), "{before} {during}");
    let held = &report["snapshot_before_release"][1];
    assert_eq!(held["deliveries"], 1, "{held}");
    // Measured across the delivering drain alone: the diagnostic the panic
    // queued before it keeps the event queue's own storage.
    let delivering = &report["snapshot_before_delivery"][1];
    let charged = allocation(during) - allocation(delivering);
    assert!(charged > CHARGE, "{delivering} {during}");
    assert_eq!(
        allocation(held) - allocation(after),
        charged,
        "{held} {after}"
    );
    assert!(peak(after) >= allocation(during), "{during} {after}");
    for (current, peak, value) in [
        ("event_records", "peak_event_records", 1),
        ("event_bytes", "peak_event_bytes", CHARGE),
        ("deliveries", "peak_deliveries", 1),
    ] {
        assert_eq!(after[current], 0, "{current}: {after}");
        assert_eq!(after[peak], value, "{peak}: {after}");
    }
    assert_eq!(after["records_drained"], 1);
    assert_eq!(after["deliveries_released"], 1);
    for unused in [
        "release_allocation_bytes",
        "peak_release_allocation_bytes",
        "request_bytes",
        "peak_request_bytes",
        "input_bytes_accepted",
        "display_bytes_delivered",
        "request_records",
        "peak_request_records",
        "operations",
        "peak_operations",
        "workers",
        "peak_workers",
    ] {
        assert_eq!(after[unused], 0, "{unused}: {after}");
    }
    assert_eq!(after["descriptors"], INSTANCE_DESCRIPTORS);
    assert_eq!(after["peak_descriptors"], INSTANCE_DESCRIPTORS);
    package.assert_clean();
}

/// The default `chunk_bytes` limit, the block a `joined-worker` holds.
#[cfg(all(target_arch = "x86_64", target_os = "linux", target_env = "gnu"))]
const CHUNK_BYTES: u64 = 65_536;
/// At most one standard-library thread handle: an `Arc` of the thread's id,
/// name and parker, 48 bytes on x86-64 GNU/Linux.
#[cfg(all(target_arch = "x86_64", target_os = "linux", target_env = "gnu"))]
const THREAD_HANDLE: u64 = 64;

/// The `allocation` scenario's startup for one instance: logging every record
/// to `logs/<name>.log`, or not at all.
#[cfg(all(target_arch = "x86_64", target_os = "linux", target_env = "gnu"))]
fn accounted(root: &Path, log: Option<String>) -> Value {
    let Some(name) = log else {
        return json!({});
    };
    let log = root.join(format!("logs/{name}.log"));
    json!({
        "diagnostics": {
            "log_path": { "present": 1, "value": path(json!(log.to_str().unwrap())) },
            "filter": "trace",
        },
    })
}

/// The steps of an instance that ended one call at a time and was cleaned up:
/// every call succeeded and its terminal evidence is stopped (`generation`).
fn assert_ended_and_released(end: &Value, release: &Value, generation: u64) {
    assert_success(&end["shutdown"]);
    assert_success(&end["run"][0]);
    assert_eq!(end["run"][1]["workers_cleanup"], CLEANUP_COMPLETE, "{end}");
    assert_eq!(drains_to_terminal(&end["drains"]).1, &stopped(generation));
    for step in ["release_communication", "release_control", "destroy"] {
        assert_success(&release[step]);
    }
}

/// LIM-02 Library and LIB-03 Library (#180): `snapshot` counts every
/// allocation the instance holds, its diagnostics dispatcher included, with
/// logging on and off, and with a worker of the library's own (the hooked
/// library's `joined-worker` fault: run joins it at once, so it never
/// allocates beside another thread, and it holds a `chunk_bytes` block, which
/// sets the peak; its thread handle, which the standard library allocates
/// from the system allocator directly, is the one block no ledger sees, so
/// those peaks differ by more than nothing and at most one handle). The
/// oracle is the host's own count of the heap
/// (x86-64 GNU/Linux only): it defines glibc's allocation entry points, which
/// the loaded library binds to, and records every block the library image's
/// code allocated until it is freed; glibc's own blocks are not the
/// library's. The host makes one call at a time. After create and after the
/// instance ended, the current and peak allocation equal the bytes the
/// library holds and the most it held at once. A warm-up lifecycle on the
/// same threads first runs the library's first call on each, whose
/// per-thread state the library warms uncharged.
#[cfg(all(target_arch = "x86_64", target_os = "linux", target_env = "gnu"))]
#[test]
fn installed_library_snapshot_counts_every_allocation_its_instance_holds() {
    let package = Package::new();
    let root = root(&package);
    let mut held = Vec::new();
    let worker = (!archive()).then_some("joined-worker");
    for (log, fault) in [
        (Some("measured"), None),
        (None, None),
        (Some("worker"), worker),
    ] {
        if log == Some("worker") && fault.is_none() {
            continue;
        }
        let report = scenario(
            &package,
            "allocation",
            &input(
                &root,
                json!({
                    "warm_up": accounted(&root, log.map(|name| format!("{name}-warm-up"))),
                    "measured": accounted(&root, log.map(str::to_owned)),
                }),
            ),
            fault,
        );
        for instance in ["warm_up", "measured"] {
            let lifecycle = &report[instance];
            assert_success(&lifecycle["create"]["call"]);
            assert_ended_and_released(&lifecycle["end"], &lifecycle["release"], 1);
        }
        let measured = &report["measured"];
        if fault.is_some() {
            let run = &measured["end"]["run"][1];
            assert_eq!(run["workers_cleanup"], CLEANUP_COMPLETE, "{run}");
        }
        for checkpoint in ["created", "ended"] {
            let observed = &measured[checkpoint];
            assert_success(&observed["snapshot"][0]);
            let (metrics, heap) = (&observed["snapshot"][1], &observed["heap"]);
            assert_eq!(
                metrics["allocation_bytes"], heap["live"],
                "{log:?} {fault:?} {checkpoint}: {observed}"
            );
            let peak = |value: &Value| value.as_u64().unwrap();
            let (ledger, oracle) = (peak(&metrics["peak_allocation_bytes"]), peak(&heap["peak"]));
            if fault.is_some() && checkpoint == "ended" {
                // The worker's `chunk_bytes` block sets the peak, which so
                // counts what the worker allocated.
                let created = peak(&measured["created"]["snapshot"][1]["allocation_bytes"]);
                assert!(ledger >= created + CHUNK_BYTES, "{observed}");
                // The standard library allocates each thread's handle from
                // the system allocator directly, bypassing every global
                // allocator, so no ledger holds the worker's: the peaks
                // differ by that one handle, and by nothing else.
                assert!(oracle > ledger, "{observed}");
                assert!(oracle - ledger <= THREAD_HANDLE, "{observed}");
            } else {
                assert_eq!(ledger, oracle, "{log:?} {fault:?} {checkpoint}: {observed}");
            }
        }
        assert_eq!(report["joined"], true);
        held.push(measured["created"]["heap"]["live"].as_u64().unwrap());
    }
    // The dispatcher is counted: logging holds more.
    assert!(held[0] > held[1], "{held:?}");
    package.assert_clean();
}

/// LIM-02 Library and LIB-03 Library (#180 with #93): a passive monitor
/// connection's allocation is its instance's. Against a fake daemon peer that
/// opens with `title-v1` and confirms shutdown's Leave, the `allocation`
/// scenario's instances (`connect`) submit a monitor Open, run until its
/// Response is ready to drain, shut down, wait for run and drain to terminal
/// evidence, keeping every delivery. With logging on and off, once run has
/// returned, the current allocation equals the host's own count of the
/// library's heap while both records (the Response and the Initial metadata)
/// are still delivered and unreleased, and the peak, which the connection's
/// request, transport and records set while it was open, equals the most the
/// host counted. A warm-up lifecycle, connected alike, runs on the same
/// threads first.
#[cfg(all(target_arch = "x86_64", target_os = "linux", target_env = "gnu"))]
#[test]
fn installed_library_snapshot_counts_a_passive_connections_allocation() {
    use support::passive::{REQUIRED, assert_left, kinds, leave_answer, open, passive_peer};
    let package = Package::new();
    let root = root(&package);
    for log in [Some("connected"), None] {
        let connect = json!({
            "peer": passive_peer(json!([leave_answer("ok", false, Value::Null)])),
            "open": open(1, &REQUIRED, &["title-v1"]),
        });
        let fields = json!({
            "warm_up": accounted(&root, log.map(|name| format!("{name}-warm-up"))),
            "measured": accounted(&root, log.map(str::to_owned)),
            "connect": connect,
        });
        let report = scenario(&package, "allocation", &input(&root, fields), None);
        for instance in ["warm_up", "measured"] {
            let lifecycle = &report[instance];
            assert_success(&lifecycle["create"]["call"]);
            let end = &lifecycle["end"];
            for call in [&end["submit"], &end["shutdown"], &end["run"][0]] {
                assert_success(call);
            }
            assert_eq!(end["readable"], true, "{end}");
            let drains = end["drains"].as_array().unwrap();
            let last = &drains.last().unwrap()["drained"];
            assert_eq!(last["kind"], TERMINAL, "{end}");
            assert_left(&last["terminal"], 1);
            let released = lifecycle["release_deliveries"].as_array().unwrap();
            assert_eq!(released.len(), drains.len() - 1, "{lifecycle}");
            released.iter().for_each(assert_success);
            for step in ["release_communication", "release_control", "destroy"] {
                assert_success(&lifecycle["release"][step]);
            }
            assert_eq!(kinds(&lifecycle["peer"]), ["hello", "open", "leave"]);
        }
        assert_eq!(report["joined"], true);
        let ended = &report["measured"]["ended"];
        assert_success(&ended["snapshot"][0]);
        let (metrics, heap) = (&ended["snapshot"][1], &ended["heap"]);
        assert_eq!(metrics["event_records"], 2, "{metrics}");
        assert_eq!(
            metrics["allocation_bytes"], heap["live"],
            "{log:?}: {ended}"
        );
        assert_eq!(
            metrics["peak_allocation_bytes"], heap["peak"],
            "{log:?}: {ended}"
        );
    }
    package.assert_clean();
}

/// LIB-03 Library (#180): instances share no allocation. While `a` is
/// alive, `b` lives its whole life beside it, one call at a time (created,
/// ended, released and destroyed), and `a`'s current and peak allocation are
/// exactly the same before, beside and after `b`. (Two instances' totals are
/// not compared: a dependency sizes some per-thread storage by the thread's
/// index, so equal startups on different owner threads can differ.)
#[test]
fn installed_library_instances_never_change_each_others_allocation() {
    let package = Package::new();
    let root = root(&package);
    let base = root.to_str().unwrap();
    let startup = |log: &str| {
        json!({
            "diagnostics": {
                "log_path": { "present": 1, "value": path(json!(format!("{base}/logs/{log}.log"))) },
                "filter": "trace",
            },
        })
    };
    let report = scenario(
        &package,
        "bystander",
        &input(&root, json!({ "a": startup("a"), "b": startup("b") })),
        None,
    );
    assert_success(&report["create_a"]["call"]);
    assert_success(&report["create_b"]["call"]);
    let metrics = |name: &str| {
        let snapshot = &report[name];
        assert_success(&snapshot[0]);
        let metrics = &snapshot[1];
        (
            metrics["allocation_bytes"].as_u64().unwrap(),
            metrics["peak_allocation_bytes"].as_u64().unwrap(),
        )
    };
    let a = metrics("a_before");
    assert_eq!(metrics("a_beside"), a, "{report:#}");
    assert_eq!(metrics("a_after"), a, "{report:#}");
    assert_ended_and_released(&report["end_b"], &report["release_b"], 1);
    assert_ended_and_released(&report["end_a"], &report["release_a"], 1);
    assert_eq!(report["joined"], json!([true, true]));
    package.assert_clean();
}

/// LIB-03 Library (#180): what the process and each caller thread keep for
/// any instance is no instance's. Instances `a` and `b` are created one after
/// the other, each ended and destroyed before the next, on the same owner
/// thread and from the same main thread, so a dependency's per-thread
/// storage, which it sizes by the thread's index, is sized alike for both.
/// Their startups are equal but for the home path, 7 bytes longer for `b`,
/// and the log path, of equal length: the home is the only copy an instance
/// keeps whose size differs. Right after create, `b`'s current and peak
/// allocation exceed `a`'s by exactly those 7 bytes, though `a` was the first
/// instance in the process.
#[test]
fn installed_library_charges_successive_instances_only_for_their_own_differences() {
    let package = Package::new();
    let root = root(&package);
    let base = root.to_str().unwrap();
    let startup = |home: &str, log: &str| {
        json!({
            "home_path": path(json!(format!("{base}/{home}"))),
            "diagnostics": {
                "log_path": { "present": 1, "value": path(json!(format!("{base}/logs/{log}.log"))) },
                "filter": "trace",
            },
        })
    };
    let (a_home, b_home) = ("a", "b-longer");
    let report = scenario(
        &package,
        "successive",
        &input(
            &root,
            json!({ "a": startup(a_home, "a"), "b": startup(b_home, "b") }),
        ),
        None,
    );
    let created = |name: &str| {
        let instance = &report[name];
        assert_success(&instance["create"]["call"]);
        assert_ended_and_released(&instance["end"], &instance["release"], 1);
        let snapshot = &instance["created"];
        assert_success(&snapshot[0]);
        let metrics = &snapshot[1];
        (
            metrics["allocation_bytes"].as_u64().unwrap(),
            metrics["peak_allocation_bytes"].as_u64().unwrap(),
        )
    };
    let (a, b) = (created("a"), created("b"));
    let longer = (b_home.len() - a_home.len()) as u64;
    assert_eq!(b, (a.0 + longer, a.1 + longer), "{report:#}");
    assert_eq!(report["joined"], true);
    package.assert_clean();
}

/// The `workers` scenario with `fault`, whose worker cleanup may take up to
/// `cleanup_ms`.
fn workers(package: &Package, fault: &str, cleanup_ms: u64) -> Option<Value> {
    if archive() {
        return None;
    }
    let root = root(package);
    let limits = json!({ "limits": { "cleanup_ms": cleanup_ms } });
    let input = input(&root, json!({ "startup": limits }));
    Some(scenario(package, "workers", &input, Some(fault)))
}

/// LIB-05 Fault (the `worker` hook): a running worker is counted; terminal evidence
/// does not claim it finished; `run` reports its completion separately, as
/// complete; destroy waits for the handles and succeeds; the owner thread is
/// joined.
#[test]
fn installed_library_reports_worker_completion_apart_from_terminal_evidence() {
    let package = Package::new();
    let Some(report) = workers(&package, "worker", 10_000) else {
        return;
    };
    let running = &report["snapshot_running"][1];
    assert_eq!(running["workers"], 1, "{running}");
    assert_eq!(running["peak_workers"], 1, "{running}");
    assert_success(&report["shutdown"]);
    let (_, terminal) = drains_to_terminal(&report["drains"]);
    assert_eq!(terminal, &stopped(1));
    let owner = &report["owner"];
    assert_success(&owner["run"][0]);
    assert_eq!(owner["run"][1]["workers_cleanup"], CLEANUP_COMPLETE);
    assert_eq!(&owner["run"][1]["terminal"], terminal);
    assert_failure(&owner["destroy_after_run"], BUSY, "busy");
    let after = &report["snapshot_after_run"][1];
    assert_eq!(after["workers"], 0, "{after}");
    assert_eq!(after["peak_workers"], 1, "{after}");
    assert_success(&report["destroy"]);
    assert_eq!(report["instance_destroyed"], true);
    assert_eq!(report["joined"], true);
    assert_all_released(&report["ledger"], 1, 0);
    package.assert_clean();
}

/// LIB-06 Fault (the `stall-cleanup` hook; the scenario names no Library
/// layer, as that needs a real worker, and none starts without the hook,
/// since Open, #93, runs an instance's connection on its owner thread inside
/// `run`): a worker whose cleanup stalls is reported as incomplete, never
/// complete: `run` returns `CM1_TIMEOUT` once `cleanup_ms` passes,
/// with the stalled worker still counted, while terminal evidence was
/// published regardless. Handles can be released, but the instance can never
/// be destroyed; the host never claims the worker joined, and ends with it
/// (whole-process fail-stop). That `run` waited `cleanup_ms` first is a
/// real-time bound: the library waits for its workers on the system's
/// clock, not its hook clock, so the release-timing suite keeps it
/// (#1820), not this one.
#[test]
fn installed_library_reports_stalled_worker_cleanup_as_incomplete_and_never_destroys() {
    let package = Package::new();
    let Some(report) = workers(&package, "stall-cleanup", 200) else {
        return;
    };
    assert_eq!(report["snapshot_running"][1]["workers"], 1);
    let (_, terminal) = drains_to_terminal(&report["drains"]);
    assert_eq!(terminal, &stopped(1));
    let owner = &report["owner"];
    assert_failure(&owner["run"][0], TIMEOUT, "timeout");
    assert_eq!(owner["run"][1]["workers_cleanup"], CLEANUP_INCOMPLETE);
    assert_eq!(&owner["run"][1]["terminal"], terminal);
    assert_failure(&owner["destroy_after_run"], BUSY, "busy");
    assert_eq!(report["snapshot_after_run"][1]["workers"], 1);
    assert_success(&report["release_communication"]);
    assert_success(&report["release_control"]);
    assert_failure(&report["destroy"], BUSY, "busy");
    assert_eq!(report["instance_destroyed"], false);
    assert_eq!(
        report["ledger"]["outstanding"], 1,
        "the instance stays owned"
    );
    package.assert_clean();
}

/// LIB-03 Library and Fault: a complete lifecycle, with a contained panic
/// in the hooked library, changes none of the process's environment,
/// working directory, signal dispositions, signal mask or standard streams.
#[test]
fn installed_library_leaves_environment_cwd_signals_and_streams_unchanged() {
    let package = Package::new();
    let root = root(&package);
    let log = root.join("logs/ambient.log");
    let startup = json!({ "diagnostics": {
        "log_path": { "present": 1, "value": path(json!(log.to_str().unwrap())) },
        "filter": "trace",
    } });
    let fault = (!archive()).then_some("panic:snapshot");
    let report = scenario(
        &package,
        "ambient",
        &input(&root, json!({ "startup": startup })),
        fault,
    );
    assert_success(&report["create"]["call"]);
    assert_eq!(
        report["snapshot"][0]["code"],
        if archive() { SUCCESS } else { INTERNAL_ERROR }
    );
    assert_success(&report["cleanup"]["destroy"]);
    assert_eq!(report["joined"], true);
    assert_eq!(report["before"], report["after"]);
    assert!(
        report["before"]["streams"]
            .as_array()
            .unwrap()
            .iter()
            .all(|stream| stream["status"] == 0)
    );
    assert!(!log_lines(&log).is_empty());
    package.assert_clean();
}

/// LIB-04 Library and Fault, and the Linux `eventfd`: the notification
/// descriptor is borrowed (the same descriptor on every call, open until
/// destroy closes it), close-on-exec, counted once in the instance's
/// descriptors (on Linux one nonblocking `eventfd`), not readable until
/// terminal evidence, and readable from then on until the library clears it.
/// The host schedules the race: a thread polling it and another using the
/// communication handle have both made progress on the live stream before
/// shutdown, polling sees the stream end, and the handle is used again after
/// that; every call succeeds and returns the same descriptor.
#[test]
fn installed_library_notification_descriptor_is_borrowed_and_safe_to_poll_racing_the_end() {
    let package = Package::new();
    let root = root(&package);
    let report = scenario(
        &package,
        "race",
        &input(&root, json!({ "startup": {} })),
        None,
    );
    assert_success(&report["create"]["call"]);
    let notifications = &report["notifications"];
    assert_success(&notifications[0]);
    assert_success(&notifications[1]);
    assert_eq!(notifications[2], true, "the same descriptor on every call");
    let descriptor = &report["descriptor"];
    assert_eq!(descriptor["open"], true);
    assert_eq!(descriptor["close_on_exec"], true);
    #[cfg(target_os = "linux")]
    {
        assert_eq!(descriptor["nonblocking"], true);
        assert_eq!(descriptor["kind"]["link"], "anon_inode:[eventfd]");
        assert_eq!(descriptor["kind"]["eventfd_count"], "0");
    }
    #[cfg(target_os = "macos")]
    assert_eq!(descriptor["kind"]["fifo"], true);
    let snapshot = &report["snapshot"][1];
    assert_eq!(snapshot["descriptors"], INSTANCE_DESCRIPTORS);
    assert_eq!(snapshot["peak_descriptors"], INSTANCE_DESCRIPTORS);
    assert_eq!(report["readable_after_create"], false);
    assert_success(&report["shutdown"]);
    assert_eq!(
        report["scheduled"],
        json!({ "live": true, "ended": true }),
        "the racer and the poller overlapped the end: {report:#}"
    );
    assert_eq!(report["poller_saw_end"], true);
    let racer = &report["racer"];
    let number = &report["descriptor_number"];
    for phase in ["running", "ending", "ended"] {
        assert_eq!(racer[phase]["failures"], 0, "{phase}: {racer}");
    }
    // The ending phase may hold no round, so only the others must have one.
    for phase in ["running", "ended"] {
        assert_eq!(racer[phase]["descriptors"], json!([number]), "{racer}");
    }
    let ending = racer["ending"]["descriptors"].as_array().unwrap();
    assert!(ending.iter().all(|used| used == number), "{racer}");
    assert_eq!(report["readable_twice"], json!([true, true]));
    let (_, terminal) = drains_to_terminal(&report["drains"]);
    assert_eq!(terminal, &stopped(1));
    assert_eq!(report["readable_after_terminal"], true);
    assert_success(&report["run"][0]);
    assert_success(&report["release_communication"]);
    assert_success(&report["release_control"]);
    assert_eq!(report["descriptor_before_destroy"]["open"], true);
    assert_success(&report["destroy"]);
    assert_eq!(report["descriptor_after_destroy"]["open"], false);
    assert_eq!(report["joined"], true);
    assert_all_released(&report["ledger"], 1, 0);
    package.assert_clean();
}
