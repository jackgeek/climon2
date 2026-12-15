//! Spec #73 Configuration model: the monitor's one startup snapshot of
//! `config.toml` (CFG-01 and INP-01, Contract layer), the `monitor` section
//! `exec` validates too, and the configuration guide that documents it
//! (CFG-01 Docs).
//! Every expectation is written here from docs/for-humans/behaviour/monitor/operational-limits.md,
//! never taken from the code under test.
use climon2_core::{
    config::{
        AttachConfig, ConfigError, ConfigSource, ExecConfig, MandatoryAllocation, MonitorConfig,
    },
    keys::ControlKey,
    layout::HomeLayout,
    protocol::TerminalSize,
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

/// A setting's accepted range and the native type it converts to.
#[derive(Clone, Copy)]
struct Kind {
    min: u64,
    max: u64,
    native: &'static str,
}

/// Byte budgets and ceilings held in `uint64_t`, positive, up to TOML's
/// largest integer (#644).
const BYTES64: Kind = Kind {
    min: 1,
    max: i64::MAX as u64,
    native: "u64",
};
/// TOML's largest integer, the 64-bit budgets' limit (#644).
const MAX64: u64 = i64::MAX as u64;
/// Counts and single-item byte ceilings held in `uint32_t`, positive.
const COUNT32: Kind = Kind {
    min: 1,
    max: u32::MAX as u64,
    native: "u32",
};
/// `resources.max_workers_per_client`, the one count that may be zero.
const WORKERS: Kind = Kind {
    min: 0,
    max: u32::MAX as u64,
    native: "u32",
};
const MILLIS: Kind = Kind {
    min: 1,
    max: 3_600_000,
    native: "u32",
};
const QUANTUM: Kind = Kind {
    min: 1,
    max: 50,
    native: "u32",
};
const FPS: Kind = Kind {
    min: 1,
    max: 120,
    native: "u32",
};
const JITTER: Kind = Kind {
    min: 0,
    max: 50,
    native: "u32",
};
const ROWS: Kind = Kind {
    min: 200,
    max: 100_000,
    native: "u32",
};

/// Every `monitor.limits` setting, in its group, with its range.
const FIELDS: [(&str, Kind); 60] = [
    ("memory.total_bytes", BYTES64),
    ("memory.client_bytes", BYTES64),
    ("memory.history_bytes_per_session", BYTES64),
    ("memory.history_bytes_total", BYTES64),
    ("memory.queue_bytes_total", BYTES64),
    ("history.max_rows", ROWS),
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
    ("deadlines.shutdown_ms", MILLIS),
    ("deadlines.final_host_ms", MILLIS),
    ("deadlines.assembly_ms", MILLIS),
    ("retry.initial_ms", MILLIS),
    ("retry.cap_ms", MILLIS),
    ("retry.jitter_percent", JITTER),
    ("retry.admission_ms", MILLIS),
    ("ui.fps", FPS),
    ("ui.client_quantum_ms", QUANTUM),
    ("ui.background_quantum_ms", QUANTUM),
    ("ui.search_bytes", BYTES64),
];

const GROUPS: [&str; 11] = [
    "memory",
    "history",
    "resources",
    "queues",
    "transfer",
    "payload",
    "scheduling",
    "discovery",
    "deadlines",
    "retry",
    "ui",
];

/// The agreed defaults, as the monitor reports its effective configuration.
fn defaults() -> Value {
    json!({
        "client": {"escape_prefix": "Ctrl+]", "take_control_key": "T"},
        "monitor": {
            "limits": {
                "memory": {
                    "total_bytes": 603_979_776,
                    "client_bytes": 67_174_400,
                    "history_bytes_per_session": 16_777_216,
                    "history_bytes_total": 268_435_456,
                    "queue_bytes_total": 67_108_864
                },
                "history": {"max_rows": 10_000},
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
                "transfer": {
                    "chunk_bytes": 65_536,
                    "drain_records": 64,
                    "drain_payload_bytes": 65_536
                },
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
                    "shutdown_ms": 10_000,
                    "final_host_ms": 1000,
                    "assembly_ms": 5000
                },
                "retry": {
                    "initial_ms": 1000,
                    "cap_ms": 30_000,
                    "jitter_percent": 20,
                    "admission_ms": 1000
                },
                "ui": {
                    "fps": 30,
                    "client_quantum_ms": 2,
                    "background_quantum_ms": 8,
                    "search_bytes": 4096
                }
            }
        }
    })
}

fn monitor(text: &str) -> Result<MonitorConfig, ConfigError> {
    MonitorConfig::parse(text.as_bytes())
}

/// `value`, a table built in JSON for brevity, written as TOML.
fn toml_text(value: &Value) -> String {
    toml::to_string(value).unwrap()
}

/// The effective values the monitor reports in its diagnostics.
fn reported(config: &MonitorConfig) -> Value {
    serde_json::from_str(&config.to_string()).unwrap()
}

fn effective(text: &str) -> Value {
    reported(&monitor(text).unwrap_or_else(|error| panic!("{text}: {error}")))
}

fn invalid(text: &str) -> String {
    match monitor(text) {
        Err(ConfigError::Invalid(detail)) => detail,
        other => panic!("{text}: expected invalid, got {other:?}"),
    }
}

/// Asserts that `text` is invalid with a detail containing `expected`.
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

/// A configuration holding each value at its `monitor.limits` path.
fn limits(settings: &[(&str, Value)]) -> Value {
    let mut root = json!({});
    for (path, value) in settings {
        set(&mut root, &format!("monitor.limits.{path}"), value.clone());
    }
    root
}

/// The defaults with each value at its `monitor.limits` path.
fn defaults_with(settings: &[(&str, Value)]) -> Value {
    let mut expected = defaults();
    for (path, value) in settings {
        set(
            &mut expected,
            &format!("monitor.limits.{path}"),
            value.clone(),
        );
    }
    expected
}

/// A configuration with `literal`, written verbatim, at one limits path.
fn literal(path: &str, literal: &str) -> String {
    toml_text(&limits(&[(path, json!("@"))])).replace("\"@\"", literal)
}

/// CFG-01 (Contract): a missing file, table or field means the documented
/// default for every setting, and the monitor reports each effective value.
#[test]
fn cfg01_missing_objects_and_fields_mean_every_documented_default() {
    let empty_groups = GROUPS
        .map(|group| format!("[monitor.limits.{group}]"))
        .join("\n");
    for text in [
        "",
        "[client]",
        "[monitor]",
        "[monitor.limits]",
        "[tui]",
        &empty_groups,
    ] {
        assert_eq!(effective(text), defaults(), "{text}");
    }
    let config = monitor("").unwrap();
    assert_eq!(
        config.escape_prefix(),
        ControlKey::from_name("Ctrl+]").unwrap()
    );
    assert!(config.tui().show_key_hints);
}

/// CFG-01 (Contract, amended by #619): `tui.show_key_hints` is a boolean
/// defaulting to true; `monitor.show_key_hints` and `monitor.bell` are no
/// longer read, whatever their value, and are not reported.
#[test]
fn cfg01_hints_moved_to_tui_and_bell_is_not_read() {
    for hints in [false, true] {
        let config = monitor(&format!("tui.show_key_hints = {hints}")).unwrap();
        assert_eq!(config.tui().show_key_hints, hints);
        assert_eq!(reported(&config), defaults());
    }
    for old in ["false", "true", "\"no\"", "[]"] {
        let text = format!("[monitor]\nbell = {old}\nshow_key_hints = {old}");
        let config = monitor(&text).unwrap();
        assert!(config.tui().show_key_hints, "{text}");
        assert_eq!(reported(&config), defaults(), "{text}");
    }
}

/// CFG-01 (Contract): every setting accepts the lower limit of its range,
/// except where the rules between settings forbid it: each event allowance
/// must exceed its progress reserve, so its smallest valid value is 2, and
/// the event bytes must fit the aggregate queue, client and total budgets;
/// the client budget, and the total containing it, must hold the client
/// library's share: one request byte, two event bytes, a one-byte frame and
/// its 1,048,576-byte instance allocation (#119), and the session's
/// 65,536-byte clipboard copy (#476).
#[test]
fn cfg01_every_setting_accepts_the_lower_limit_of_its_range() {
    let settings: Vec<_> = FIELDS
        .iter()
        .map(|(path, kind)| match *path {
            "memory.total_bytes" | "memory.client_bytes" => (*path, json!(1_114_116)),
            "queues.event_bytes" | "queues.event_records" | "memory.queue_bytes_total" => {
                (*path, json!(2))
            }
            _ => (*path, json!(kind.min)),
        })
        .collect();
    accepted(&settings);
}

/// CFG-01 (Contract): every setting accepts the upper limit of its range,
/// TOML's largest integer for 64-bit budgets and the largest `u32` for
/// counts. The client's queues share its budget with the library, so they
/// take a quarter of it each; the progress reserves stay below their
/// allowances (see the reserve rule), and the bytes reserve leaves the
/// largest chunk its ordinary capacity.
#[test]
fn cfg01_every_setting_accepts_the_upper_limit_of_its_range() {
    let settings: Vec<_> = FIELDS
        .iter()
        .map(|(path, kind)| match *path {
            "queues.request_bytes" | "queues.event_bytes" => (*path, json!(MAX64 / 4)),
            "queues.progress_bytes" => (*path, json!(MAX64 / 4 - u64::from(u32::MAX))),
            "queues.progress_records" => (*path, json!(u32::MAX - 1)),
            _ => (*path, json!(kind.max)),
        })
        .collect();
    accepted(&settings);
}

/// CFG-01 (Contract): one past either end of every range is an explicit
/// error, including overflow of the native type. A value outside the range is
/// refused in the one shape every range uses, which names the setting. TOML
/// has no integer past 9223372036854775807, so one past the 64-bit budgets'
/// limit is not TOML (#644).
#[test]
fn cfg01_one_past_every_range_is_rejected() {
    for (path, kind) in FIELDS {
        let setting = format!("monitor.limits.{path}");
        let range = format!(
            "{setting} must be an integer from {} to {}",
            kind.min, kind.max
        );
        let below = match kind.min {
            0 => (
                String::from("-1"),
                format!(
                    "{setting}: invalid value: integer `-1`, expected {}",
                    kind.native
                ),
            ),
            min => ((min - 1).to_string(), range.clone()),
        };
        let above = match kind.native {
            "u32" if kind.max == u64::from(u32::MAX) => (
                String::from("4294967296"),
                format!("{setting}: invalid value: integer `4294967296`, expected u32"),
            ),
            _ => ((kind.max + 1).to_string(), range),
        };
        for (value, expected) in [below, above] {
            match monitor(&literal(path, &value)) {
                Err(ConfigError::Invalid(detail)) => {
                    assert_eq!(detail, expected, "{path} = {value}");
                }
                Err(ConfigError::Malformed(_)) if value == "9223372036854775808" => {}
                other => panic!("{path} = {value}: {other:?}"),
            }
        }
    }
}

/// CFG-01 (Contract, #644): TOML has no null, so no setting can be turned
/// off with one; the old spellings are wrong types.
#[test]
fn cfg01_no_known_setting_takes_a_null() {
    for (text, expected) in [
        (
            "client.escape_prefix = \"null\"",
            "client.escape_prefix: invalid key string \"null\"",
        ),
        (
            "client.take_control_key = false",
            "client.take_control_key: invalid type: boolean `false`, expected a string",
        ),
    ] {
        assert_eq!(invalid(text), expected);
    }
}

/// CFG-01 (Contract): wrong types are errors for every known setting: only
/// integers count and only tables group. Each names its setting's path.
#[test]
fn cfg01_wrong_types_are_errors() {
    for (path, _) in FIELDS {
        for wrong in ["\"1\"", "1.5", "1e3", "1.0", "true", "[]", "{}"] {
            let detail = invalid(&literal(path, wrong));
            let expected = format!("monitor.limits.{path}: invalid type: ");
            assert!(detail.starts_with(&expected), "{path} = {wrong}: {detail}");
        }
    }
    for group in GROUPS {
        for wrong in ["1", "\"x\"", "true", "[]", "[1,2]"] {
            let detail = invalid(&literal(group, wrong));
            let expected = format!("monitor.limits.{group}: invalid type: ");
            assert!(detail.starts_with(&expected), "{group} = {wrong}: {detail}");
            assert!(detail.ends_with("expected a table"), "{detail}");
        }
    }
    for wrong in ["1", "\"x\"", "[]", "true"] {
        rejects(&format!("monitor = {wrong}"), "monitor: invalid type");
        rejects(
            &format!("monitor.limits = {wrong}"),
            "monitor.limits: invalid type",
        );
    }
}

/// CFG-01 (Contract, #644): a key given twice, known or not, is not TOML.
#[test]
fn cfg01_duplicate_known_fields_are_errors() {
    for (path, kind) in FIELDS {
        let (group, field) = path.split_once('.').unwrap();
        let value = kind.min;
        let text = format!("[monitor.limits.{group}]\n{field} = {value}\n{field} = {value}");
        assert!(
            matches!(monitor(&text), Err(ConfigError::Malformed(_))),
            "{text}"
        );
    }
    for text in [
        "[monitor]\n[monitor]",
        "[monitor.limits]\n[monitor.limits]",
        "[tui]\nshow_key_hints = true\nshow_key_hints = true",
        "[client]\n[client]",
        "future = 1\nfuture = 2",
    ] {
        assert!(
            matches!(monitor(text), Err(ConfigError::Malformed(_))),
            "{text}"
        );
    }
}

/// CFG-01 (Contract): unknown and unrelated settings are ignored whatever
/// their value, at every level, and the monitor ignores `scrollback`
/// entirely.
#[test]
fn cfg01_unknown_and_unrelated_settings_are_ignored() {
    let text = r#"
        future = [1, { x = "y" }]
        scrollback = { max_rows = "many" }
        [client]
        other = 2
        [monitor]
        future = "x"
        [monitor.limits]
        future = { memory = 1 }
        memory = { future_bytes = -1 }
        deadlines = { later_ms = "x" }
        ui = { theme = [] }
    "#;
    assert_eq!(effective(text), defaults());
}

/// The detail of the cross-field rule that refuses `settings`.
fn refused(settings: &[(&str, Value)]) -> String {
    invalid(&toml_text(&limits(settings)))
}

fn accepted(settings: &[(&str, Value)]) {
    assert_eq!(
        effective(&toml_text(&limits(settings))),
        defaults_with(settings),
        "{settings:?}"
    );
}

const TOTAL: u64 = 603_979_776;

fn at(path: &str, value: u64) -> (&str, Value) {
    (path, json!(value))
}

/// The default `memory.total_bytes`, which the file sets, so that a
/// limit past it is refused rather than raising it (#970).
fn total() -> (&'static str, Value) {
    at("memory.total_bytes", TOTAL)
}

/// CFG-01 (Contract): each sub-budget fits the total that includes it:
/// accepted at the limit, refused one past it when the file sets both,
/// naming both settings.
#[test]
fn cfg01_sub_budgets_fit_their_totals() {
    accepted(&[at("memory.client_bytes", TOTAL)]);
    assert!(
        refused(&[total(), at("memory.client_bytes", TOTAL + 1)]).contains(
            "monitor.limits.memory.client_bytes (603979777) may not exceed monitor.limits.memory.total_bytes (603979776)"
        )
    );
    accepted(&[at("memory.history_bytes_total", TOTAL)]);
    assert!(
        refused(&[total(), at("memory.history_bytes_total", TOTAL + 1)]).contains(
            "monitor.limits.memory.history_bytes_total (603979777) may not exceed monitor.limits.memory.total_bytes (603979776)"
        )
    );
    accepted(&[at("memory.queue_bytes_total", TOTAL)]);
    assert!(
        refused(&[total(), at("memory.queue_bytes_total", TOTAL + 1)]).contains(
            "monitor.limits.memory.queue_bytes_total (603979777) may not exceed monitor.limits.memory.total_bytes (603979776)"
        )
    );
    let history_total = 268_435_456;
    accepted(&[
        at("memory.client_bytes", TOTAL),
        at("memory.history_bytes_per_session", history_total),
    ]);
    assert!(
        refused(&[
            at("memory.client_bytes", TOTAL),
            at("memory.history_bytes_total", history_total),
            at("memory.history_bytes_per_session", history_total + 1),
        ])
        .contains(
            "monitor.limits.memory.history_bytes_per_session (268435457) may not exceed monitor.limits.memory.history_bytes_total (268435456)"
        )
    );
    let per_session = 16_777_216;
    accepted(&[at("memory.client_bytes", per_session)]);
    assert!(
        refused(&[
            at("memory.history_bytes_per_session", per_session),
            at("memory.client_bytes", per_session - 1)
        ])
        .contains(
            "monitor.limits.memory.history_bytes_per_session (16777216) may not exceed monitor.limits.memory.client_bytes (16777215)"
        )
    );
}

/// CFG-01 (Contract): reservations consume the total too: a thread stack and
/// a release reservation each fit `memory.total_bytes`.
#[test]
fn cfg01_reservations_fit_the_total() {
    for reservation in ["stack_bytes", "release_bytes"] {
        let path = format!("resources.{reservation}");
        accepted(&[at(&path, TOTAL)]);
        assert!(refused(&[total(), at(&path, TOTAL + 1)]).contains(&format!(
            "monitor.limits.resources.{reservation} (603979777) may not exceed monitor.limits.memory.total_bytes (603979776)"
        )));
    }
}

/// CFG-01 (Contract): every other monitor byte budget fits the total that
/// includes it: one delivery's payload, a discovery batch, a metadata file and
/// the search text each fit `memory.total_bytes`.
#[test]
fn cfg01_other_monitor_byte_budgets_fit_the_total() {
    for budget in [
        "transfer.drain_payload_bytes",
        "discovery.batch_bytes",
        "discovery.metadata_file_bytes",
        "ui.search_bytes",
    ] {
        accepted(&[at(budget, TOTAL)]);
        assert!(refused(&[total(), at(budget, TOTAL + 1)]).contains(&format!(
            "monitor.limits.{budget} (603979777) may not exceed monitor.limits.memory.total_bytes (603979776)"
        )));
    }
}

/// #115 (owner decision on toast limits): `ui.toast_records` and
/// `ui.toast_bytes` are no longer settings: like any unknown field they are
/// ignored, whatever their type or value, even past every budget, and the
/// effective configuration does not report them.
#[test]
fn cfg01_the_removed_toast_limits_are_ignored() {
    let text = "[monitor.limits.ui]\ntoast_records = \"many\"\ntoast_bytes = 9223372036854775807";
    assert_eq!(effective(text), defaults());
    let reported = monitor(text).unwrap().to_string();
    assert!(!reported.contains("toast"), "{reported}");
}

/// CFG-01 (Contract): the daemon owns notification assembly, so
/// `payload.assembly_bytes` and `payload.assembly_records` are not monitor
/// budgets: past `memory.total_bytes` and at their native maxima, they are
/// accepted.
#[test]
fn cfg01_daemon_owned_assembly_limits_are_outside_the_total() {
    accepted(&[at("payload.assembly_bytes", TOTAL + 1)]);
    accepted(&[
        at("payload.assembly_bytes", MAX64),
        at("payload.assembly_records", u64::from(u32::MAX)),
    ]);
}

/// CFG-01 (Contract): each client's request and event queues fit both the
/// aggregate queue budget and the client's own budget. The client library's
/// share holds each queue and is checked first (#970), so a queue past the
/// client's budget is refused as a share past it.
#[test]
fn cfg01_client_queues_fit_the_queue_and_client_budgets() {
    let budget = 67_108_864;
    let roomy_total = at("memory.queue_bytes_total", TOTAL);
    let roomy_client = at("memory.client_bytes", TOTAL);
    let client = at("memory.client_bytes", budget);
    let queued = at("memory.queue_bytes_total", budget);
    for queue in ["request_bytes", "event_bytes"] {
        let path = format!("queues.{queue}");
        accepted(&[roomy_client.clone(), at(&path, budget)]);
        assert!(
            refused(&[roomy_client.clone(), queued.clone(), at(&path, budget + 1)]).contains(&format!(
                "monitor.limits.queues.{queue} (67108865) may not exceed monitor.limits.memory.queue_bytes_total (67108864)"
            ))
        );
        let detail = refused(&[roomy_total.clone(), client.clone(), at(&path, budget + 1)]);
        assert!(
            detail.starts_with("the client library's share (")
                && detail.ends_with("may not exceed monitor.limits.memory.client_bytes (67108864)"),
            "{detail}"
        );
    }
}

/// LIM-01 (Monitor: the client budget split, #119; the held copy, #476):
/// the client library's share of a client's budget, its request and event
/// queues, one wire frame and its 1,048,576-byte instance allocation
/// (3,407,872 bytes by default), and the session's 65,536-byte clipboard
/// copy fit that budget: accepted at the limit, refused one byte short, and
/// an overflowing share is refused rather than wrapped.
#[test]
fn lim01_the_client_library_share_fits_the_client_budget() {
    let small_history = at("memory.history_bytes_per_session", 1);
    accepted(&[small_history.clone(), at("memory.client_bytes", 3_473_408)]);
    assert!(
        refused(&[small_history, at("memory.client_bytes", 3_473_407)]).contains(
            "the client library's share (monitor.limits.queues.request_bytes + monitor.limits.queues.event_bytes + monitor.limits.payload.wire_frame_bytes + its 1048576-byte instance allocation) and its 65536-byte clipboard copy (3473408) may not exceed monitor.limits.memory.client_bytes (3473407)"
        )
    );
    let overflowing = [
        ("memory.total_bytes", json!(MAX64)),
        ("memory.client_bytes", json!(MAX64 - 1)),
        ("memory.queue_bytes_total", json!(MAX64)),
        ("queues.event_bytes", json!(MAX64 - 1)),
    ];
    let share = MAX64 - 1 + 262_144 + 1_048_576 + 1_048_576 + 65_536;
    assert!(refused(&overflowing).contains(&format!(
        "its 1048576-byte instance allocation) and its 65536-byte clipboard copy ({share}) may not exceed monitor.limits.memory.client_bytes ({})",
        MAX64 - 1
    )));
}

/// The largest event allowance a client's budget at its limit holds beside
/// the default request queue, wire frame, library instance and clipboard
/// copy.
const LARGEST_EVENTS: u64 = MAX64 - 262_144 - 1_048_576 - 1_048_576 - 65_536;

/// CFG-01 (Contract): each progress reserve sits inside its event allowance
/// and leaves room for ordinary work, up to the largest allowance.
#[test]
fn cfg01_progress_reserves_leave_room_in_their_event_allowances() {
    // The largest event allowance, with nothing else in its way: every budget
    // that contains it at its maximum, and the smallest chunk and record.
    let largest_allowance = [
        ("memory.total_bytes", json!(MAX64)),
        ("memory.client_bytes", json!(MAX64)),
        ("memory.queue_bytes_total", json!(MAX64)),
        ("transfer.chunk_bytes", json!(1)),
        ("payload.metadata_record_bytes", json!(1)),
        ("queues.event_bytes", json!(LARGEST_EVENTS)),
    ];
    let mut room = largest_allowance.to_vec();
    room.push(("queues.progress_bytes", json!(LARGEST_EVENTS - 1)));
    accepted(&room);
    let mut full = largest_allowance.to_vec();
    full.push(("queues.progress_bytes", json!(LARGEST_EVENTS)));
    assert!(refused(&full).contains(&format!(
        "monitor.limits.queues.progress_bytes ({LARGEST_EVENTS}) must be less than monitor.limits.queues.event_bytes ({LARGEST_EVENTS})"
    )));
    accepted(&[("queues.progress_records", json!(1023))]);
    assert!(
        refused(&[
            ("queues.event_records", json!(1024)),
            ("queues.progress_records", json!(1024))
        ])
        .contains(
            "monitor.limits.queues.progress_records (1024) must be less than monitor.limits.queues.event_records (1024)"
        )
    );
    assert!(
        refused(&[
            ("queues.event_records", json!(1)),
            ("queues.progress_records", json!(1))
        ])
        .contains("must be less than monitor.limits.queues.event_records (1)")
    );
}

const ORDINARY: &str = "monitor.limits.queues.event_bytes - monitor.limits.queues.progress_bytes";

/// CFG-01 (Contract): the largest chunk fits one request, the ordinary event
/// capacity beside the progress reserve, and one delivery; refused when the
/// file sets both sides.
#[test]
fn cfg01_the_largest_chunk_fits_usable_capacity() {
    let chunk = 65_536;
    let set_chunk = ("transfer.chunk_bytes", json!(chunk));
    accepted(&[("queues.request_bytes", json!(chunk))]);
    assert!(
        refused(&[set_chunk.clone(), ("queues.request_bytes", json!(chunk - 1))]).contains(
            "monitor.limits.transfer.chunk_bytes (65536) may not exceed monitor.limits.queues.request_bytes (65535)"
        )
    );
    accepted(&[("queues.event_bytes", json!(65_536 + chunk))]);
    assert!(
        refused(&[
            set_chunk.clone(),
            ("queues.event_bytes", json!(65_536 + chunk - 1))
        ])
        .contains(&format!(
            "monitor.limits.transfer.chunk_bytes (65536) may not exceed {ORDINARY} (65535)"
        ))
    );
    accepted(&[("transfer.drain_payload_bytes", json!(chunk))]);
    assert!(
        refused(&[set_chunk, ("transfer.drain_payload_bytes", json!(chunk - 1))]).contains(
            "monitor.limits.transfer.chunk_bytes (65536) may not exceed monitor.limits.transfer.drain_payload_bytes (65535)"
        )
    );
}

/// CFG-01 (Contract): the largest metadata record fits the progress reserve,
/// the ordinary event capacity and one delivery; refused when the file sets
/// both sides.
#[test]
fn cfg01_the_largest_record_fits_usable_capacity() {
    let record = 16_384;
    let set_record = ("payload.metadata_record_bytes", json!(record));
    accepted(&[("queues.progress_bytes", json!(record))]);
    assert!(
        refused(&[set_record.clone(), ("queues.progress_bytes", json!(record - 1))]).contains(
            "monitor.limits.payload.metadata_record_bytes (16384) may not exceed monitor.limits.queues.progress_bytes (16383)"
        )
    );
    let small_chunk = ("transfer.chunk_bytes", json!(1));
    accepted(&[
        small_chunk.clone(),
        ("queues.event_bytes", json!(65_536 + record)),
    ]);
    assert!(
        refused(&[
            small_chunk.clone(),
            set_record.clone(),
            ("queues.event_bytes", json!(65_536 + record - 1))
        ])
        .contains(&format!(
            "monitor.limits.payload.metadata_record_bytes (16384) may not exceed {ORDINARY} (16383)"
        ))
    );
    accepted(&[
        small_chunk.clone(),
        ("transfer.drain_payload_bytes", json!(record)),
    ]);
    assert!(
        refused(&[
            small_chunk,
            set_record,
            ("transfer.drain_payload_bytes", json!(record - 1))
        ])
        .contains(
            "monitor.limits.payload.metadata_record_bytes (16384) may not exceed monitor.limits.transfer.drain_payload_bytes (16383)"
        )
    );
}

/// CFG-01 (Contract): the per-client quantum may not exceed the aggregate
/// background quantum, and the initial retry delay may not exceed its cap;
/// refused when the file sets both.
#[test]
fn cfg01_quanta_and_retry_delays_are_ordered() {
    accepted(&[("ui.client_quantum_ms", json!(8))]);
    let background = ("ui.background_quantum_ms", json!(8));
    assert!(refused(&[background, ("ui.client_quantum_ms", json!(9))]).contains(
        "monitor.limits.ui.client_quantum_ms (9) may not exceed monitor.limits.ui.background_quantum_ms (8)"
    ));
    accepted(&[("retry.initial_ms", json!(30_000))]);
    let cap = ("retry.cap_ms", json!(30_000));
    assert!(refused(&[cap, ("retry.initial_ms", json!(30_001))]).contains(
        "monitor.limits.retry.initial_ms (30001) may not exceed monitor.limits.retry.cap_ms (30000)"
    ));
}

/// One 500x200 session's mandatory allocation, as documented in
/// docs/for-humans/behaviour/monitor/operational-limits.md: the monitor's one shared parser, and
/// the session's current model and the first history chunk, which holds its
/// recent page (#166).
const LARGEST: MandatoryAllocation = MandatoryAllocation {
    size: TerminalSize {
        cols: 500,
        rows: 200,
    },
    parser: 2_097_152,
    current_model: 4_850_887,
    recent_page: 12_115_200,
};

/// The current model and recent page together, and beside them the client
/// library's default share of the client's budget: 262,144 request bytes,
/// 1,048,576 event bytes, one 1,048,576-byte wire frame and its
/// 1,048,576-byte instance allocation (#119), and the session's 65,536-byte
/// clipboard copy (#476). A client's budget holds them.
const MODEL_AND_PAGE: u64 = 16_966_087 + 3_407_872 + 65_536;

/// The parser too, which the aggregate budget holds once beside them.
const WITH_PARSER: u64 = MODEL_AND_PAGE + 2_097_152;

/// Whether the limits holding `settings` hold [`LARGEST`].
fn hold(settings: &[(&str, Value)]) -> Result<(), ConfigError> {
    let text = toml_text(&limits(settings));
    let config = monitor(&text).unwrap();
    config.settings().limits.hold(LARGEST, 16_384).map(|_| ())
}

/// The refusal of limits that cannot hold [`LARGEST`].
fn short(detail: &str) -> Result<(), ConfigError> {
    Err(ConfigError::Invalid(detail.to_owned()))
}

/// `total` as the aggregate memory budget, and as each budget it contains
/// that would otherwise exceed it.
fn total_of(total: u64) -> Vec<(&'static str, Value)> {
    [
        "memory.total_bytes",
        "memory.client_bytes",
        "memory.history_bytes_total",
        "memory.queue_bytes_total",
        "resources.release_bytes",
    ]
    .into_iter()
    .map(|path| at(path, total))
    .collect()
}

/// CFG-01 (Contract): the aggregate memory budget holds the monitor's one
/// shared parser and one session's mandatory allocation at the largest
/// session geometry: its current model and recent page, all together,
/// accepted at the limit and refused one byte short, naming the total first
/// because it contains every other budget.
#[test]
fn cfg01_the_total_holds_the_parser_and_the_largest_current_model_and_recent_page() {
    assert_eq!(hold(&total_of(WITH_PARSER)), Ok(()));
    assert_eq!(
        hold(&total_of(WITH_PARSER - 1)),
        short(
            "the parser and the current model and recent page of a 500x200 session, its client library's share and its clipboard copy (22536647) may not exceed monitor.limits.memory.total_bytes (22536646)"
        )
    );
}

/// CFG-01 (Contract), LIM-01 (Monitor: the client budget split, #119): each
/// client's budget holds one session's mandatory allocation at the largest
/// session geometry too: its current model and recent page together beside
/// the client library's share, accepted at the limit and refused one byte
/// short under the default total.
#[test]
fn cfg01_the_client_budget_holds_the_largest_current_model_and_recent_page() {
    assert_eq!(hold(&[at("memory.client_bytes", MODEL_AND_PAGE)]), Ok(()));
    assert_eq!(
        hold(&[at("memory.client_bytes", MODEL_AND_PAGE - 1)]),
        short(
            "the current model and recent page of a 500x200 session, its client library's share and its clipboard copy (20439495) may not exceed monitor.limits.memory.client_bytes (20439494)"
        )
    );
}

/// CFG-01 (Contract): the history total holds the history that keeps the
/// largest session's recent page, and is checked before each session's
/// history budget, which it contains, so a refusal names the limit to raise:
/// accepted at the limit and refused one byte short.
#[test]
fn cfg01_the_history_total_holds_the_largest_recent_page() {
    let page = 12_115_200;
    let history = |bytes| {
        [
            at("memory.history_bytes_total", bytes),
            at("memory.history_bytes_per_session", bytes),
        ]
    };
    assert_eq!(hold(&history(page)), Ok(()));
    assert_eq!(
        hold(&history(page - 1)),
        short(
            "the recent page of a 500x200 session (12115200) may not exceed monitor.limits.memory.history_bytes_total (12115199)"
        )
    );
}

/// CFG-01 (Contract): each session's history budget holds the history that
/// keeps the largest session's recent page: accepted at the limit and refused
/// one byte short.
#[test]
fn cfg01_the_history_budget_holds_the_largest_recent_page() {
    let page = 12_115_200;
    assert_eq!(
        hold(&[at("memory.history_bytes_per_session", page)]),
        Ok(())
    );
    assert_eq!(
        hold(&[at("memory.history_bytes_per_session", page - 1)]),
        short(
            "the recent page of a 500x200 session (12115200) may not exceed monitor.limits.memory.history_bytes_per_session (12115199)"
        )
    );
}

/// INP-01 (Contract, amended by #619 and #644): the monitor shares the
/// client bindings and their rules; neither key can be turned off, and one
/// left out takes its default.
#[test]
fn inp01_the_monitor_shares_the_client_keys_and_neither_can_be_turned_off() {
    let config =
        monitor("[client]\nescape_prefix = \"Ctrl+[\"\ntake_control_key = \"Ctrl+\\\\\"").unwrap();
    assert_eq!(config.escape_prefix().byte(), 0x1B);
    assert_eq!(config.take_control_key().byte(), 0x1C);
    let mut expected = defaults();
    set(&mut expected, "client.escape_prefix", json!("Ctrl+["));
    set(&mut expected, "client.take_control_key", json!("Ctrl+\\"));
    assert_eq!(reported(&config), expected);
    for (text, expected) in [
        (
            "client.take_control_key = \"Ctrl+[\"",
            "client: take_control_key may not be Ctrl+[",
        ),
        (
            "client = { escape_prefix = \"Ctrl+T\", take_control_key = \"ctrl+t\" }",
            "client: escape_prefix and take_control_key are the same key",
        ),
        (
            "client.escape_prefix = \"Alt+x\"",
            "client.escape_prefix: invalid key string \"Alt+x\"",
        ),
        (
            "client.escape_prefix = false",
            "client.escape_prefix: invalid type: boolean `false`, expected a string",
        ),
    ] {
        assert_eq!(invalid(text), expected, "{text}");
    }
}

/// CFG-01 (Contract): `exec` validates the whole file, the `monitor` and
/// `tui` sections included, while `attach` still validates only `client`.
#[test]
fn cfg01_exec_validates_the_monitor_section_and_attach_ignores_it() {
    for (text, expected) in [
        (
            "monitor = []",
            "monitor: invalid type: sequence, expected a table",
        ),
        (
            "monitor.limits.history.max_rows = 199",
            "monitor.limits.history.max_rows must be an integer from 200 to 100000",
        ),
        (
            "monitor.limits.retry = { initial_ms = 30001, cap_ms = 30000 }",
            "monitor.limits.retry.initial_ms (30001) may not exceed monitor.limits.retry.cap_ms (30000)",
        ),
        (
            "tui.show_key_hints = 1",
            "tui.show_key_hints must be true or false",
        ),
        (
            "[[tui.status_bar.items]]\nitem = \"status\"\nwidth = 0",
            "tui.status_bar.items[1].width must be 1 to 65535 cells or \"1%\" to \"100%\"",
        ),
    ] {
        match ExecConfig::parse(text.as_bytes()) {
            Err(ConfigError::Invalid(detail)) => assert_eq!(detail, expected),
            other => panic!("{text}: {other:?}"),
        }
        assert_eq!(
            AttachConfig::parse(text.as_bytes()).unwrap(),
            AttachConfig::default()
        );
    }
    let valid = "[client]\nescape_prefix = \"Ctrl+B\"\n[tui]\nshow_key_hints = false\n[monitor.limits.history]\nmax_rows = 200";
    assert_eq!(
        ExecConfig::parse(valid.as_bytes())
            .unwrap()
            .client
            .escape_prefix(),
        ControlKey::from_name("Ctrl+B")
    );
    assert_eq!(
        AttachConfig::parse(valid.as_bytes())
            .unwrap()
            .client
            .escape_prefix(),
        ControlKey::from_name("Ctrl+B")
    );
}

fn home(name: &str) -> HomeLayout {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("monitor-config-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    HomeLayout::resolve(Some(root.as_os_str()), &root).unwrap()
}

/// CFG-01 (Contract): the monitor's snapshot comes from the one read of
/// `config.toml` in the climon2 home: a missing file means every default,
/// a later edit changes nothing already read, and malformed TOML is an
/// explicit error.
#[test]
fn cfg01_the_snapshot_is_one_read_of_the_home_configuration() {
    let home = home("snapshot");
    let missing = ConfigSource::read(&home).unwrap();
    assert_eq!(reported(&missing.monitor().unwrap()), defaults());
    fs::write(home.config(), "tui.show_key_hints = false").unwrap();
    let source = ConfigSource::read(&home).unwrap();
    fs::write(home.config(), "tui.show_key_hints = 1").unwrap();
    assert!(!source.monitor().unwrap().tui().show_key_hints);
    fs::write(home.config(), "[monitor").unwrap();
    match ConfigSource::read(&home).unwrap().monitor() {
        Err(ConfigError::Malformed(detail)) => {
            assert!(detail.ends_with("at line 1, column 9"), "{detail}");
        }
        other => panic!("{other:?}"),
    }
    fs::remove_dir_all(home.root()).unwrap();
}

/// The configuration guide's documented configuration: its first TOML block.
fn documented_configuration() -> &'static str {
    let guide = include_str!("../../../docs/for-humans/guide/configuration.md");
    let block = guide.split_once("```toml\n").unwrap().1;
    block.split_once("\n```").unwrap().0
}

/// The documented TOML as JSON, to compare with the reported values.
fn plain(documented: &str) -> Value {
    serde_json::to_value(documented.parse::<toml::Table>().unwrap()).unwrap()
}

/// CFG-01 (Docs): the configuration guide spells out every client and
/// monitor setting with its default, as TOML that both `exec` and the
/// monitor accept, and keeps the Escape and Alt warning on the line above
/// `escape_prefix`.
#[test]
fn cfg01_the_guide_documents_every_default_and_the_escape_warning() {
    let documented = documented_configuration();
    let spelled = plain(documented);
    assert_eq!(spelled["client"], defaults()["client"]);
    assert_eq!(spelled["monitor"], defaults()["monitor"]);
    assert_eq!(effective(documented), defaults(), "{documented}");
    assert_eq!(
        ExecConfig::parse(documented.as_bytes()).unwrap(),
        ExecConfig::default()
    );
    let lines: Vec<_> = documented.lines().map(str::trim).collect();
    let prefix = lines
        .iter()
        .position(|line| line.starts_with("escape_prefix"))
        .unwrap();
    assert_eq!(
        lines[prefix - 1],
        "# Ctrl+[ is Escape: it delays bare Escape, and in the monitor legacy Alt+s/x/j/? may trigger the shortcuts."
    );
}

/// Every `cm1_limits` field, in header order.
fn native_fields(limits: &climon2_core::native::Limits) -> [u64; 27] {
    [
        limits.client_bytes,
        limits.request_bytes,
        limits.event_bytes,
        limits.progress_bytes,
        limits.drain_payload_bytes,
        limits.request_records.into(),
        limits.event_records.into(),
        limits.progress_records.into(),
        limits.deliveries.into(),
        limits.operations.into(),
        limits.chunk_bytes.into(),
        limits.drain_records.into(),
        limits.wire_frame_bytes.into(),
        limits.metadata_record_bytes.into(),
        limits.title_bytes.into(),
        limits.notification_title_bytes.into(),
        limits.notification_body_bytes.into(),
        limits.max_workers.into(),
        limits.operation_ms.into(),
        limits.kill_ms.into(),
        limits.restoration_stall_ms.into(),
        limits.restoration_total_ms.into(),
        limits.delivery_stall_ms.into(),
        limits.leave_ms.into(),
        limits.cleanup_ms.into(),
        limits.start_ms.into(),
        limits.reserved.into(),
    ]
}

/// #106 (client supervisor, shared discovery): the monitor hands each library
/// instance the effective `monitor.limits` its header fields name (native
/// contract, "Startup, limits and resources"), its own discovery the
/// `scheduling.probes` and `discovery` bounds, and its start lanes
/// `scheduling.loads` and `scheduling.starts`, bounded at exit by
/// `deadlines.shutdown_ms` and then `deadlines.final_host_ms` (#118), and
/// each session's terminal model
/// `history.max_rows` (#108). `memory.client_bytes` is split: the library
/// gets its request and event queues, one wire frame and its 1,048,576-byte
/// instance allocation, 3,407,872 bytes by default, and the model the rest
/// (LIM-01 Monitor, #119). Expected values are the documented defaults with
/// one setting of each kind changed. Its UI reads `ui.fps` and the work
/// quanta (#119). Admission reads the `resources` reservations,
/// `memory.total_bytes`, `scheduling.newer_start_burst`, `deadlines.load_ms`
/// and `retry.admission_ms` (#120; LIM-04 Monitor).
#[test]
fn the_monitor_reads_its_library_discovery_and_scheduling_limits() {
    let text = limits(&[
        ("memory.client_bytes", json!(33_554_432)),
        ("queues.deliveries", json!(5)),
        ("transfer.drain_records", json!(17)),
        ("payload.title_bytes", json!(2048)),
        ("resources.max_workers_per_client", json!(0)),
        ("deadlines.leave_ms", json!(4321)),
        ("scheduling.probes", json!(3)),
        ("scheduling.loads", json!(4)),
        ("scheduling.starts", json!(6)),
        ("scheduling.newer_start_burst", json!(3)),
        ("deadlines.load_ms", json!(2500)),
        ("deadlines.shutdown_ms", json!(7000)),
        ("resources.stack_bytes", json!(1_048_577)),
        ("resources.descriptors_per_client", json!(11)),
        ("resources.descriptors_per_load", json!(13)),
        ("resources.descriptor_headroom", json!(17)),
        ("resources.release_bytes", json!(5_000_001)),
        ("retry.admission_ms", json!(750)),
        ("deadlines.final_host_ms", json!(1234)),
        ("discovery.pass_ms", json!(1500)),
        ("discovery.batch_records", json!(7)),
        ("discovery.batch_bytes", json!(65_536)),
        ("discovery.metadata_file_bytes", json!(4096)),
        ("discovery.metadata_depth", json!(9)),
        ("history.max_rows", json!(250)),
        ("retry.initial_ms", json!(250)),
        ("retry.cap_ms", json!(4000)),
        ("retry.jitter_percent", json!(35)),
        ("ui.fps", json!(12)),
        ("memory.total_bytes", json!(500_000_000)),
        ("memory.history_bytes_total", json!(200_000_000)),
        ("memory.history_bytes_per_session", json!(20_000_000)),
        ("ui.client_quantum_ms", json!(3)),
        ("ui.background_quantum_ms", json!(9)),
    ]);
    let text = toml_text(&text);
    let config = monitor(&text).unwrap();
    let limits = &config.settings().limits;
    assert_eq!(
        native_fields(&limits.library()),
        [
            3_407_872, 262_144, 1_048_576, 65_536, 65_536, 64, 1024, 32, 5, 16, 65_536, 17,
            1_048_576, 16_384, 2048, 4096, 8192, 0, 5000, 10_000, 5000, 60_000, 5000, 4321, 10_000,
            10_000, 0,
        ]
    );
    let discovery = limits.discovery();
    assert_eq!(
        (
            discovery.probes,
            discovery.pass_ms,
            discovery.batch_records,
            discovery.batch_bytes,
            discovery.metadata_file_bytes,
            discovery.metadata_depth,
        ),
        (3, 1500, 7, 65_536, 4096, 9)
    );
    let lanes = limits.lanes();
    assert_eq!(
        (
            lanes.loads,
            lanes.starts,
            lanes.newer_start_burst,
            lanes.load_ms,
            lanes.shutdown_ms,
            lanes.final_host_ms
        ),
        (4, 6, 3, 2500, 7000, 1234)
    );
    let admission = limits.admission();
    assert_eq!(
        admission,
        climon2_core::config::Admission {
            total_bytes: 500_000_000,
            stack_bytes: 1_048_577,
            max_workers_per_client: 0,
            descriptors_per_client: 11,
            descriptors_per_load: 13,
            descriptor_headroom: 17,
            release_bytes: 5_000_001,
            admission_ms: 750,
        }
    );
    let model = limits.model();
    assert_eq!((model.bytes, model.history_rows), (30_081_024, 250));
    let retry = limits.retry();
    assert_eq!(
        (retry.initial_ms, retry.cap_ms, retry.jitter_percent),
        (250, 4000, 35)
    );
    let memory = limits.memory();
    assert_eq!(
        (
            memory.total_bytes,
            memory.history_bytes_per_session,
            memory.history_bytes_total
        ),
        (500_000_000, 20_000_000, 200_000_000)
    );
    let cadence = limits.cadence();
    assert_eq!(
        (
            cadence.fps,
            cadence.client_quantum_ms,
            cadence.background_quantum_ms
        ),
        (12, 3, 9)
    );
    assert_eq!(config.take_control_key().to_string(), "T");
}
