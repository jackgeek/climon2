//! #514 (spec #488): LIM-08 at the Contract layer. The relay reads a
//! `relay.limits` section with `monitor.limits`' field names, defaults and
//! validation wherever a field applies (queues, transfers, payloads,
//! discovery, scheduling, resources, deadlines and a memory total), a
//! 268435456-byte memory total, and no fields for terminal models, history
//! or the UI. Every expectation is written here from the limits resolution
//! (#412, items 5 and 6) and docs/for-humans/behaviour/monitor/operational-limits.md,
//! never taken from the code under test.
use climon2_core::config::{ConfigError, RelayConfig};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
struct Kind {
    min: u64,
    max: u64,
}

/// Up to TOML's largest integer (#644).
const BYTES64: Kind = Kind { min: 1, max: MAX64 };
const MAX64: u64 = i64::MAX as u64;
const COUNT32: Kind = Kind {
    min: 1,
    max: u32::MAX as u64,
};
const WORKERS: Kind = Kind {
    min: 0,
    max: u32::MAX as u64,
};
const MILLIS: Kind = Kind {
    min: 1,
    max: 3_600_000,
};

/// Every `relay.limits` setting, in its group, with its range.
const FIELDS: [(&str, Kind); 47] = [
    ("memory.total_bytes", BYTES64),
    ("memory.queue_bytes_total", BYTES64),
    ("resources.stack_bytes", BYTES64),
    ("resources.max_workers_per_client", WORKERS),
    ("resources.descriptors_per_client", COUNT32),
    ("resources.descriptors_per_load", COUNT32),
    ("resources.descriptor_headroom", COUNT32),
    ("resources.release_bytes", BYTES64),
    ("queues.request_bytes", BYTES64),
    ("queues.request_records", COUNT32),
    ("queues.event_bytes", BYTES64),
    ("queues.event_records", COUNT32),
    ("queues.progress_bytes", BYTES64),
    ("queues.progress_records", COUNT32),
    ("queues.deliveries", COUNT32),
    ("queues.operations", COUNT32),
    ("transfer.chunk_bytes", COUNT32),
    ("transfer.drain_records", COUNT32),
    ("transfer.drain_payload_bytes", BYTES64),
    ("payload.wire_frame_bytes", COUNT32),
    ("payload.metadata_record_bytes", COUNT32),
    ("payload.title_bytes", COUNT32),
    ("payload.notification_title_bytes", COUNT32),
    ("payload.notification_body_bytes", COUNT32),
    ("payload.assembly_records", COUNT32),
    ("payload.assembly_bytes", BYTES64),
    ("scheduling.probes", COUNT32),
    ("scheduling.loads", COUNT32),
    ("scheduling.starts", COUNT32),
    ("scheduling.newer_start_burst", COUNT32),
    ("discovery.pass_ms", MILLIS),
    ("discovery.stall_ms", MILLIS),
    ("discovery.batch_records", COUNT32),
    ("discovery.batch_bytes", BYTES64),
    ("discovery.metadata_file_bytes", BYTES64),
    ("discovery.metadata_depth", COUNT32),
    ("deadlines.load_ms", MILLIS),
    ("deadlines.start_ms", MILLIS),
    ("deadlines.operation_ms", MILLIS),
    ("deadlines.kill_ms", MILLIS),
    ("deadlines.restoration_stall_ms", MILLIS),
    ("deadlines.restoration_total_ms", MILLIS),
    ("deadlines.delivery_stall_ms", MILLIS),
    ("deadlines.leave_ms", MILLIS),
    ("deadlines.cleanup_ms", MILLIS),
    ("deadlines.final_host_ms", MILLIS),
    ("deadlines.assembly_ms", MILLIS),
];

const GROUPS: [&str; 8] = [
    "memory",
    "resources",
    "queues",
    "transfer",
    "payload",
    "scheduling",
    "discovery",
    "deadlines",
];

/// The agreed defaults: the monitor's, with a 256 MiB total and no client
/// or history budget.
fn defaults() -> Value {
    json!({
        "memory": {"total_bytes": 268_435_456, "queue_bytes_total": 67_108_864},
        "resources": {
            "stack_bytes": 2_097_152,
            "max_workers_per_client": 2,
            "descriptors_per_client": 12,
            "descriptors_per_load": 12,
            "descriptor_headroom": 64,
            "release_bytes": 67_108_864
        },
        "queues": {
            "request_bytes": 262_144,
            "request_records": 64,
            "event_bytes": 1_048_576,
            "event_records": 1024,
            "progress_bytes": 65_536,
            "progress_records": 32,
            "deliveries": 8,
            "operations": 16
        },
        "transfer": {"chunk_bytes": 65_536, "drain_records": 64, "drain_payload_bytes": 65_536},
        "payload": {
            "wire_frame_bytes": 1_048_576,
            "metadata_record_bytes": 16_384,
            "title_bytes": 4096,
            "notification_title_bytes": 4096,
            "notification_body_bytes": 8192,
            "assembly_records": 32,
            "assembly_bytes": 65_536
        },
        "scheduling": {"probes": 8, "loads": 2, "starts": 8, "newer_start_burst": 8},
        "discovery": {
            "pass_ms": 30_000,
            "stall_ms": 5000,
            "batch_records": 128,
            "batch_bytes": 1_048_576,
            "metadata_file_bytes": 262_144,
            "metadata_depth": 32
        },
        "deadlines": {
            "load_ms": 10_000,
            "start_ms": 10_000,
            "operation_ms": 5000,
            "kill_ms": 10_000,
            "restoration_stall_ms": 5000,
            "restoration_total_ms": 60_000,
            "delivery_stall_ms": 5000,
            "leave_ms": 5000,
            "cleanup_ms": 10_000,
            "final_host_ms": 1000,
            "assembly_ms": 5000
        }
    })
}

fn relay(text: &str) -> Result<RelayConfig, ConfigError> {
    RelayConfig::parse(text.as_bytes())
}

/// The effective `relay.limits`, as the relay logs them at its start.
fn effective(text: &str) -> Value {
    let config = relay(text).unwrap_or_else(|error| panic!("{text}: {error}"));
    serde_json::from_str(&config.limits.to_string()).unwrap()
}

/// Why `text` is invalid.
fn invalid(text: &str) -> String {
    match relay(text) {
        Err(ConfigError::Invalid(detail)) => detail,
        other => panic!("{text}: expected invalid, got {other:?}"),
    }
}

fn rejects(text: &str, expected: &str) {
    let detail = invalid(text);
    assert!(detail.contains(expected), "{text}: {detail}");
}

/// Puts `value` at a dotted path, creating the objects above it.
fn set(root: &mut Value, path: &str, value: Value) {
    let (parents, leaf) = path.rsplit_once('.').unwrap_or(("", path));
    let mut node = root;
    for name in parents.split('.').filter(|name| !name.is_empty()) {
        node = node
            .as_object_mut()
            .unwrap()
            .entry(name)
            .or_insert_with(|| json!({}));
    }
    node.as_object_mut().unwrap().insert(leaf.to_owned(), value);
}

/// A configuration holding each value at its `relay.limits` path, as TOML.
fn limits(settings: &[(&str, Value)]) -> String {
    let mut root = json!({});
    for (path, value) in settings {
        set(&mut root, &format!("relay.limits.{path}"), value.clone());
    }
    toml::to_string(&root).unwrap()
}

fn literal(path: &str, literal: &str) -> String {
    limits(&[(path, json!("@"))]).replace("\"@\"", literal)
}

fn accepted(settings: &[(&str, Value)]) {
    let mut expected = defaults();
    for (path, value) in settings {
        set(&mut expected, path, value.clone());
    }
    assert_eq!(effective(&limits(settings)), expected, "{settings:?}");
}

fn at(path: &str, value: u64) -> (&str, Value) {
    (path, json!(value))
}

/// LIM-08 (LM5-6): a missing file, section, table or field means the
/// documented default for every setting, the memory total 268435456 bytes.
#[test]
fn lim02_missing_objects_and_fields_mean_every_documented_default() {
    let groups: Vec<_> = GROUPS
        .iter()
        .map(|group| format!("[relay.limits.{group}]"))
        .collect();
    for text in [
        String::new(),
        "[relay]".to_owned(),
        "[relay.limits]".to_owned(),
        groups.join("\n"),
    ] {
        assert_eq!(effective(&text), defaults(), "{text}");
    }
}

/// LIM-08 (LM5): every setting accepts each end of its range, as the
/// monitor's does, with the totals at their highest. The ends a rule
/// between settings refuses are checked against those rules below.
#[test]
fn lim02_every_setting_accepts_each_end_of_its_range() {
    let ruled_low = [
        "memory.total_bytes",
        "memory.queue_bytes_total",
        "queues.request_bytes",
        "queues.event_bytes",
        "queues.event_records",
        "queues.progress_bytes",
        "transfer.drain_payload_bytes",
        "payload.wire_frame_bytes",
    ];
    // TOML's largest integer leaves no room in the total for the rest of
    // the library's share beside a queue at it.
    let ruled_high = [
        "queues.request_bytes",
        "queues.event_bytes",
        "queues.progress_bytes",
        "queues.progress_records",
        "transfer.chunk_bytes",
        "payload.metadata_record_bytes",
    ];
    for (path, kind) in FIELDS {
        let ends = [
            (kind.min, ruled_low.contains(&path)),
            (kind.max, ruled_high.contains(&path)),
        ];
        for (value, ruled) in ends {
            if ruled {
                continue;
            }
            let mut settings = vec![
                at("memory.total_bytes", MAX64),
                at("memory.queue_bytes_total", MAX64),
            ];
            settings.retain(|(total, _)| *total != path);
            settings.push(at(path, value));
            accepted(&settings);
        }
    }
}

/// LIM-08 (LM5): one past either end of every range is refused in the
/// monitor's shape, naming the setting by its `relay.limits` path; past
/// TOML's largest integer the file is not TOML.
#[test]
fn lim02_one_past_every_range_is_refused_by_its_relay_name() {
    for (path, kind) in FIELDS {
        let setting = format!("relay.limits.{path}");
        let range = format!(
            "{setting} must be an integer from {} to {}",
            kind.min, kind.max
        );
        let below = match kind.min {
            0 => (
                "-1".to_owned(),
                format!("{setting}: invalid value: integer `-1`"),
            ),
            min => ((min - 1).to_string(), range.clone()),
        };
        let above = match kind.max {
            max if max == u64::from(u32::MAX) => (
                "4294967296".to_owned(),
                format!("{setting}: invalid value: integer `4294967296`"),
            ),
            max => ((max + 1).to_string(), range),
        };
        for (value, expected) in [below, above] {
            match relay(&literal(path, &value)) {
                Err(ConfigError::Invalid(detail)) => {
                    assert!(detail.starts_with(&expected), "{path} = {value}: {detail}");
                }
                Err(ConfigError::Malformed(_)) if kind.max == MAX64 => {}
                other => panic!("{path} = {value}: {other:?}"),
            }
        }
    }
}

/// LIM-08 (LM5): wrong types are errors for every setting and every group,
/// named by their path; a key given twice is not TOML (#644).
#[test]
fn lim02_null_wrong_types_and_duplicates_are_errors() {
    for (path, _) in FIELDS {
        for wrong in ["\"1\"", "1.5", "true", "[]", "{}"] {
            rejects(
                &literal(path, wrong),
                &format!("relay.limits.{path}: invalid type"),
            );
        }
        let (group, field) = path.split_once('.').unwrap();
        let text = format!("[relay.limits.{group}]\n{field} = 1\n{field} = 1");
        assert!(
            matches!(relay(&text), Err(ConfigError::Malformed(_))),
            "{text}"
        );
    }
    for group in GROUPS {
        for wrong in ["1", "\"x\"", "[]"] {
            rejects(&literal(group, wrong), "expected a table");
        }
    }
    for wrong in ["1", "[]"] {
        rejects(
            &format!("relay.limits = {wrong}"),
            "relay.limits: invalid type",
        );
    }
}

/// LIM-08 (LM5): the monitor's fields for terminal models, history, the UI
/// and its own shutdown (#1278) do not exist for the relay, so they are
/// ignored as any unknown field is, whatever their value; so is an unknown
/// field.
#[test]
fn lim02_fields_that_exist_only_for_the_monitor_are_ignored() {
    for shutdown in ["10000", "0", "3600001", "-1", "\"x\"", "[]", "{ x = 1 }"] {
        let text = format!("relay.limits.deadlines.shutdown_ms = {shutdown}");
        assert_eq!(effective(&text), defaults(), "{text}");
    }
    let text = r#"
        [relay.limits]
        memory = { client_bytes = 0, history_bytes_per_session = "x", history_bytes_total = [] }
        history = { max_rows = 1 }
        retry = { initial_ms = 0, cap_ms = "x", jitter_percent = 99, admission_ms = [] }
        ui = { fps = 0, client_quantum_ms = 51, search_bytes = {} }
        future = { x = 1 }
        deadlines = { later_ms = -1 }
    "#;
    assert_eq!(effective(text), defaults());
}

/// LIM-08 (LM5-6): the queue total and every other byte budget fit the
/// memory total; each client's queues fit the queue total; accepted at the
/// limit and refused one past it when the file sets both, naming both
/// settings.
#[test]
fn lim02_budgets_fit_the_memory_total_and_queues_the_queue_total() {
    const TOTAL: u64 = 268_435_456;
    for budget in [
        "memory.queue_bytes_total",
        "resources.stack_bytes",
        "resources.release_bytes",
        "discovery.batch_bytes",
        "discovery.metadata_file_bytes",
    ] {
        accepted(&[at(budget, TOTAL)]);
        let past = [at("memory.total_bytes", TOTAL), at(budget, TOTAL + 1)];
        assert_eq!(
            invalid(&limits(&past)),
            format!(
                "relay.limits.{budget} ({}) may not exceed relay.limits.memory.total_bytes ({TOTAL})",
                TOTAL + 1
            )
        );
    }
    let drain = [
        at("transfer.drain_payload_bytes", 5_000_000),
        at("memory.total_bytes", 4_999_999),
        at("memory.queue_bytes_total", 1),
        at("resources.stack_bytes", 1),
        at("resources.release_bytes", 1),
    ];
    assert_eq!(
        invalid(&limits(&drain)),
        "relay.limits.transfer.drain_payload_bytes (5000000) may not exceed \
         relay.limits.memory.total_bytes (4999999)"
    );
    const QUEUED: u64 = 67_108_864;
    for queue in ["queues.request_bytes", "queues.event_bytes"] {
        let past = [
            at("memory.queue_bytes_total", QUEUED),
            at(queue, QUEUED + 1),
        ];
        assert!(
            invalid(&limits(&past)).starts_with(&format!(
                "relay.limits.{queue} ({}) may not exceed relay.limits.memory.queue_bytes_total ({QUEUED})",
                QUEUED + 1
            )),
            "{queue}"
        );
    }
}

/// LIM-08 (LM5): the client library's whole share, its request and event
/// queues, one wire frame and its 1048576-byte instance allocation, fits
/// the memory total.
#[test]
fn lim02_the_client_library_share_fits_the_memory_total() {
    let share = 262_144 + 1_048_576 + 1_048_576 + 1_048_576;
    let small = |total: u64| {
        limits(&[
            at("memory.total_bytes", total),
            at("memory.queue_bytes_total", 1_310_720),
            at("resources.stack_bytes", 1),
            at("resources.release_bytes", 1),
            at("discovery.batch_bytes", 1),
            at("discovery.metadata_file_bytes", 1),
        ])
    };
    relay(&small(share)).unwrap();
    assert_eq!(
        invalid(&small(share - 1)),
        format!(
            "the client library's share (relay.limits.queues.request_bytes + \
             relay.limits.queues.event_bytes + relay.limits.payload.wire_frame_bytes + \
             its 1048576-byte instance allocation) ({share}) may not exceed \
             relay.limits.memory.total_bytes ({})",
            share - 1
        )
    );
}

/// LIM-08 (LM5): the monitor's rules between one client's queues,
/// transfers and payloads hold for the relay, by its own names, when the
/// file sets both sides.
#[test]
fn lim02_the_rules_between_queues_transfers_and_payloads_hold() {
    for (settings, expected) in [
        (
            vec![
                at("queues.event_bytes", 1_048_576),
                at("queues.progress_bytes", 1_048_576),
            ],
            "relay.limits.queues.progress_bytes (1048576) must be less than \
             relay.limits.queues.event_bytes (1048576)",
        ),
        (
            vec![
                at("queues.event_records", 1024),
                at("queues.progress_records", 1024),
            ],
            "relay.limits.queues.progress_records (1024) must be less than \
             relay.limits.queues.event_records (1024)",
        ),
        (
            vec![
                at("transfer.chunk_bytes", 65_537),
                at("transfer.drain_payload_bytes", 65_536),
            ],
            "relay.limits.transfer.chunk_bytes (65537) may not exceed \
             relay.limits.transfer.drain_payload_bytes (65536)",
        ),
        (
            vec![
                at("payload.metadata_record_bytes", 65_537),
                at("queues.progress_bytes", 65_536),
            ],
            "relay.limits.payload.metadata_record_bytes (65537) may not exceed \
             relay.limits.queues.progress_bytes (65536)",
        ),
        (
            vec![at("payload.wire_frame_bytes", 16_383)],
            "relay.limits.payload.wire_frame_bytes (16383) must be at least 16384, \
             the least record ceiling a link allows",
        ),
    ] {
        assert_eq!(invalid(&limits(&settings)), expected);
    }
}

/// LIM-08 (LM1, LM5): the relay's settings set the startup limits of the
/// client instances it creates, each from the setting the native contract
/// names, the library's share as its client budget; and its admission
/// works within its own memory total.
#[test]
fn lim02_the_relay_limits_set_each_client_instance_and_admission() {
    let text = limits(&[
        at("memory.total_bytes", 100_000_000),
        at("queues.event_bytes", 2_000_000),
        at("payload.wire_frame_bytes", 524_288),
        at("deadlines.delivery_stall_ms", 4000),
        at("deadlines.leave_ms", 1500),
        at("resources.descriptor_headroom", 32),
        at("scheduling.probes", 3),
        at("discovery.pass_ms", 700),
    ]);
    let limits = relay(&text).unwrap().limits;
    let library = limits.library();
    assert_eq!(
        library.client_bytes,
        262_144 + 2_000_000 + 524_288 + 1_048_576
    );
    assert_eq!(library.event_bytes, 2_000_000);
    assert_eq!(library.wire_frame_bytes, 524_288);
    assert_eq!(library.delivery_stall_ms, 4000);
    assert_eq!(library.leave_ms, 1500);
    let admission = limits.admission();
    assert_eq!(admission.total_bytes, 100_000_000);
    assert_eq!(admission.descriptor_headroom, 32);
    assert_eq!(admission.release_bytes, 67_108_864);
    let discovery = limits.discovery();
    assert_eq!((discovery.probes, discovery.pass_ms), (3, 700));
}
