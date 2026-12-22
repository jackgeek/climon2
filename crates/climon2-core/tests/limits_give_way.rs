//! #1052 (resolution #970, spec #963): a limit the file leaves unset gives
//! way to the limits it sets, in `monitor.limits` and `relay.limits` alike.
//! The values the file sets never change. Between two limits the unset one
//! follows the set one, up or down; the chunk and the metadata record fall
//! to fit the normal event space, or the event queue rises when they are
//! set; a ceiling rises to hold the client library's share and the
//! monitor's terminal model, and nothing in them is lowered. A limit that
//! would have to move back or leave its range is refused, naming the
//! setting that moved it. The loader reports each limit that moved. Every
//! expectation is written from the resolution and
//! docs/for-humans/behaviour/monitor/operational-limits.md, never taken
//! from the code under test.
use climon2_core::{
    config::{ConfigError, Fitted, MandatoryAllocation, MonitorConfig, RelayConfig},
    protocol::TerminalSize,
};
use serde_json::Value;

const MAX64: u64 = i64::MAX as u64;
const MAX32: u64 = u32::MAX as u64;
const BYTES64: (u64, u64) = (1, MAX64);
const COUNT32: (u64, u64) = (1, MAX32);
const WORKERS: (u64, u64) = (0, MAX32);
const MILLIS: (u64, u64) = (1, 3_600_000);

/// Every setting the monitor and the relay share, with its range.
const SHARED: [(&str, (u64, u64)); 36] = [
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
    ("scheduling.probes", COUNT32),
    ("discovery.pass_ms", MILLIS),
    ("discovery.batch_records", COUNT32),
    ("discovery.batch_bytes", BYTES64),
    ("discovery.metadata_file_bytes", BYTES64),
    ("discovery.metadata_depth", COUNT32),
    ("deadlines.start_ms", MILLIS),
    ("deadlines.operation_ms", MILLIS),
    ("deadlines.kill_ms", MILLIS),
    ("deadlines.restoration_stall_ms", MILLIS),
    ("deadlines.restoration_total_ms", MILLIS),
    ("deadlines.delivery_stall_ms", MILLIS),
    ("deadlines.leave_ms", MILLIS),
    ("deadlines.cleanup_ms", MILLIS),
];

/// The monitor's own settings, with their ranges.
const MONITOR_ONLY: [(&str, (u64, u64)); 23] = [
    ("memory.total_bytes", BYTES64),
    ("memory.client_bytes", BYTES64),
    ("memory.history_bytes_per_session", BYTES64),
    ("memory.history_bytes_total", BYTES64),
    ("history.max_rows", (200, 100_000)),
    ("payload.assembly_records", COUNT32),
    ("payload.assembly_bytes", BYTES64),
    ("payload.clipboard_kib", (1, 65_536)),
    ("scheduling.loads", COUNT32),
    ("scheduling.starts", COUNT32),
    ("scheduling.newer_start_burst", COUNT32),
    ("deadlines.load_ms", MILLIS),
    ("deadlines.shutdown_ms", MILLIS),
    ("deadlines.final_host_ms", MILLIS),
    ("deadlines.assembly_ms", MILLIS),
    ("retry.initial_ms", MILLIS),
    ("retry.cap_ms", MILLIS),
    ("retry.jitter_percent", (0, 50)),
    ("retry.admission_ms", MILLIS),
    ("ui.fps", (1, 120)),
    ("ui.client_quantum_ms", (1, 50)),
    ("ui.background_quantum_ms", (1, 50)),
    ("ui.search_bytes", BYTES64),
];

/// The relay's own settings, with their ranges.
const RELAY_ONLY: [(&str, (u64, u64)); 2] = [
    ("memory.total_bytes", BYTES64),
    ("memory.queue_bytes_total", BYTES64),
];

/// Every rule between two limits the monitor and the relay share, as
/// (smaller, larger, whether the smaller must be strictly less).
const SHARED_RULES: [(&str, &str, bool); 5] = [
    ("resources.stack_bytes", "memory.total_bytes", false),
    ("resources.release_bytes", "memory.total_bytes", false),
    ("transfer.drain_payload_bytes", "memory.total_bytes", false),
    ("discovery.batch_bytes", "memory.total_bytes", false),
    ("discovery.metadata_file_bytes", "memory.total_bytes", false),
];

/// The relay's own rules between two limits.
const RELAY_RULES: [(&str, &str, bool); 3] = [
    ("queues.request_bytes", "memory.queue_bytes_total", false),
    ("queues.event_bytes", "memory.queue_bytes_total", false),
    ("memory.queue_bytes_total", "memory.total_bytes", false),
];

/// The rules between one client's queues, transfers and payloads.
const FLOW_RULES: [(&str, &str, bool); 6] = [
    ("queues.progress_bytes", "queues.event_bytes", true),
    ("queues.progress_records", "queues.event_records", true),
    ("transfer.chunk_bytes", "queues.request_bytes", false),
    (
        "transfer.chunk_bytes",
        "transfer.drain_payload_bytes",
        false,
    ),
    (
        "payload.metadata_record_bytes",
        "queues.progress_bytes",
        false,
    ),
    (
        "payload.metadata_record_bytes",
        "transfer.drain_payload_bytes",
        false,
    ),
];

/// The monitor's own rules between two limits.
const MONITOR_RULES: [(&str, &str, bool); 9] = [
    ("memory.client_bytes", "memory.total_bytes", false),
    ("memory.history_bytes_total", "memory.total_bytes", false),
    ("ui.search_bytes", "memory.total_bytes", false),
    (
        "memory.history_bytes_per_session",
        "memory.history_bytes_total",
        false,
    ),
    (
        "memory.history_bytes_per_session",
        "memory.client_bytes",
        false,
    ),
    ("queues.request_bytes", "memory.client_bytes", false),
    ("queues.event_bytes", "memory.client_bytes", false),
    ("ui.client_quantum_ms", "ui.background_quantum_ms", false),
    ("retry.initial_ms", "retry.cap_ms", false),
];

/// One of the two sections of limits, read as its program reads it.
#[derive(Clone, Copy)]
enum Section {
    Monitor,
    Relay,
}

/// The effective limits as JSON, and each limit that moved.
type Loaded = (Value, Vec<Fitted>);

impl Section {
    fn prefix(self) -> &'static str {
        match self {
            Self::Monitor => "monitor.limits",
            Self::Relay => "relay.limits",
        }
    }

    fn settings(self) -> Vec<(&'static str, (u64, u64))> {
        let own: &[_] = match self {
            Self::Monitor => &MONITOR_ONLY,
            Self::Relay => &RELAY_ONLY,
        };
        own.iter().chain(&SHARED).copied().collect()
    }

    fn rules(self) -> Vec<(&'static str, &'static str, bool)> {
        let own: &[_] = match self {
            Self::Monitor => &MONITOR_RULES,
            Self::Relay => &RELAY_RULES,
        };
        own.iter()
            .chain(&SHARED_RULES)
            .chain(&FLOW_RULES)
            .copied()
            .collect()
    }

    /// A file setting each value at its path in this section.
    fn text(self, settings: &[(&str, u64)]) -> String {
        settings
            .iter()
            .map(|(path, value)| format!("{}.{path} = {value}\n", self.prefix()))
            .collect()
    }

    fn load(self, settings: &[(&str, u64)]) -> Result<Loaded, String> {
        let text = self.text(settings);
        let loaded = match self {
            Self::Monitor => MonitorConfig::parse(text.as_bytes()).map(|config| {
                let json: Value = serde_json::from_str(&config.to_string()).unwrap();
                (
                    json["monitor"]["limits"].clone(),
                    config.settings().limits.fitted(),
                )
            }),
            Self::Relay => RelayConfig::parse(text.as_bytes()).map(|config| {
                let json = serde_json::from_str(&config.limits.to_string()).unwrap();
                (json, config.limits.fitted())
            }),
        };
        loaded.map_err(|error| match error {
            ConfigError::Invalid(detail) => detail,
            other => panic!("{text}: {other:?}"),
        })
    }

    fn loads(self, settings: &[(&str, u64)]) -> Loaded {
        self.load(settings)
            .unwrap_or_else(|detail| panic!("{settings:?}: {detail}"))
    }

    fn refused(self, settings: &[(&str, u64)]) -> String {
        match self.load(settings) {
            Err(detail) => detail,
            Ok(loaded) => panic!("{settings:?}: loaded {loaded:?}"),
        }
    }

    fn full(self, path: &str) -> String {
        format!("{}.{path}", self.prefix())
    }
}

/// The value at the dotted `path` of `limits`.
fn value(limits: &Value, path: &str) -> u64 {
    path.split('.')
        .fold(limits, |node, key| &node[key])
        .as_u64()
        .unwrap_or_else(|| panic!("{path}"))
}

fn fitted(path: &str, value: u64, fits: &str) -> Fitted {
    Fitted {
        path: path.to_owned(),
        value,
        fits: fits.to_owned(),
    }
}

/// Asserts that a file setting only `path` to `set` either loads, keeping
/// that value, with every limit that moved reported as fitting it, or is
/// refused by a rule that names no other setting the file could change:
/// another limit is named only as moved to fit `path`, or as part of a sum
/// or difference that a rule compares whole.
fn loads_or_names_only(section: Section, path: &str, set: u64) -> Option<Loaded> {
    let full = section.full(path);
    let defaults = section.loads(&[]).0;
    match section.load(&[(path, set)]) {
        Ok((limits, moved)) => {
            assert_eq!(value(&limits, path), set, "{full} = {set}");
            for (other, _) in section.settings() {
                let (now, default) = (value(&limits, other), value(&defaults, other));
                let reported = moved.iter().find(|m| m.path == section.full(other));
                match reported {
                    Some(m) => assert_eq!((m.value, m.fits.as_str()), (now, full.as_str())),
                    None => assert!(now == default || other == path, "{full} = {set}: {other}"),
                }
            }
            Some((limits, moved))
        }
        Err(detail) => {
            assert!(detail.contains(&full), "{full} = {set}: {detail}");
            names_only(section, &detail, &full);
            None
        }
    }
}

/// Asserts that every setting `detail` names other than `full` is a moved
/// limit fitting `full`, or a part of a sum or difference.
fn names_only(section: Section, detail: &str, full: &str) {
    let prefix = format!("{}.", section.prefix());
    for (at, _) in detail.match_indices(&prefix) {
        let name: String = detail[at..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.')
            .collect();
        let after = &detail[at + name.len()..];
        let before = &detail[..at];
        let moved = after.starts_with(" (")
            && (after.contains(&format!("raised to fit {full})"))
                || after.contains(&format!("lowered to fit {full})")));
        let part = [" + ", " - "]
            .iter()
            .any(|op| after.starts_with(op) || before.ends_with(op));
        assert!(name == full || moved || part, "{full}: {name} in {detail}");
    }
}

/// #970's example: a file that sets only each session's history budget
/// above the default history total loads; the history total and the
/// client's budget rise to hold it, and the memory total rises to hold
/// them. The loader reports each, fitting the history budget.
#[test]
fn a_history_budget_past_the_defaults_raises_the_budgets_that_hold_it() {
    let per_session = 1_073_741_824;
    let set = [("memory.history_bytes_per_session", per_session)];
    let (limits, moved) = Section::Monitor.loads(&set);
    for path in [
        "memory.history_bytes_total",
        "memory.client_bytes",
        "memory.total_bytes",
    ] {
        assert_eq!(value(&limits, path), per_session, "{path}");
    }
    let fits = "monitor.limits.memory.history_bytes_per_session";
    assert_eq!(
        moved,
        [
            fitted("monitor.limits.memory.total_bytes", per_session, fits),
            fitted("monitor.limits.memory.client_bytes", per_session, fits),
            fitted(
                "monitor.limits.memory.history_bytes_total",
                per_session,
                fits
            ),
        ]
    );
}

/// #970's example: a memory total below the default history total loads,
/// and the history total falls to it; nothing else moves.
#[test]
fn a_small_total_lowers_the_history_total() {
    let total = 134_217_728;
    let (limits, moved) = Section::Monitor.loads(&[("memory.total_bytes", total)]);
    assert_eq!(value(&limits, "memory.history_bytes_total"), total);
    assert_eq!(
        moved,
        [fitted(
            "monitor.limits.memory.history_bytes_total",
            total,
            "monitor.limits.memory.total_bytes"
        )]
    );
}

/// #970's accepted cost: a file that sets only a 65,536-byte event queue
/// loads, with the progress reserve one byte below it and the largest chunk
/// and metadata record squeezed into the one byte of normal event space.
#[test]
fn an_event_queue_squeezes_the_limits_inside_it() {
    for section in [Section::Monitor, Section::Relay] {
        let (limits, moved) = section.loads(&[("queues.event_bytes", 65_536)]);
        let fits = section.full("queues.event_bytes");
        let expected = [
            ("queues.progress_bytes", 65_535),
            ("transfer.chunk_bytes", 1),
            ("payload.metadata_record_bytes", 1),
        ];
        for (path, bytes) in expected {
            assert_eq!(value(&limits, path), bytes, "{path}");
        }
        let expected = expected.map(|(path, bytes)| fitted(&section.full(path), bytes, &fits));
        assert_eq!(moved, expected);
    }
}

/// The chunk and the metadata record fit the normal event space: set past
/// it with the event queue unset, the event queue rises and the progress
/// reserve is not lowered; set with the event queue too, the file is
/// refused.
#[test]
fn a_chunk_or_record_past_the_normal_event_space_raises_the_event_queue() {
    for section in [Section::Monitor, Section::Relay] {
        let chunk = 2_000_000;
        let set = [
            ("transfer.chunk_bytes", chunk),
            ("queues.request_bytes", chunk),
            ("transfer.drain_payload_bytes", chunk),
        ];
        let (limits, _) = section.loads(&set);
        assert_eq!(value(&limits, "queues.progress_bytes"), 65_536);
        assert_eq!(value(&limits, "queues.event_bytes"), chunk + 65_536);
        let mut both = set.to_vec();
        both.push(("queues.event_bytes", chunk));
        let ordinary = format!(
            "{} - {}",
            section.full("queues.event_bytes"),
            section.full("queues.progress_bytes")
        );
        assert_eq!(
            section.refused(&both),
            format!(
                "{} ({chunk}) may not exceed {ordinary} ({})",
                section.full("transfer.chunk_bytes"),
                chunk - 65_536
            )
        );
        let record = 600_000;
        let set = [
            ("payload.metadata_record_bytes", record),
            ("queues.progress_bytes", record),
            ("transfer.drain_payload_bytes", record),
        ];
        let (limits, _) = section.loads(&set);
        assert_eq!(value(&limits, "queues.event_bytes"), 2 * record);
    }
}

/// #970: a raised limit that meets a ceiling the file set is refused, and
/// the refusal names the setting that raised it.
#[test]
fn a_raised_limit_that_meets_a_set_ceiling_is_refused() {
    let set = [
        ("memory.history_bytes_per_session", 1_073_741_824),
        ("memory.total_bytes", 536_870_912),
    ];
    assert_eq!(
        Section::Monitor.refused(&set),
        "monitor.limits.memory.history_bytes_total (1073741824, raised to fit \
         monitor.limits.memory.history_bytes_per_session) may not exceed \
         monitor.limits.memory.total_bytes (536870912)"
    );
    for section in [Section::Monitor, Section::Relay] {
        let set = [
            ("payload.metadata_record_bytes", 500_000),
            ("transfer.drain_payload_bytes", 500_000),
            ("queues.event_bytes", 400_000),
        ];
        assert_eq!(
            section.refused(&set),
            format!(
                "{} (500000, raised to fit {}) must be less than {} (400000)",
                section.full("queues.progress_bytes"),
                section.full("payload.metadata_record_bytes"),
                section.full("queues.event_bytes"),
            )
        );
    }
}

/// #970: a limit that would have to leave its range is refused, naming the
/// moved value and the setting that moved it.
#[test]
fn a_limit_that_would_leave_its_range_is_refused() {
    for section in [Section::Monitor, Section::Relay] {
        assert_eq!(
            section.refused(&[("queues.event_records", 1)]),
            format!(
                "{} (0, lowered to fit {}) must be an integer from 1 to 4294967295",
                section.full("queues.progress_records"),
                section.full("queues.event_records"),
            )
        );
    }
}

/// #970: a limit that moved one way never moves back. A client budget
/// lowered to fit a small total does not rise again to hold the client
/// library's share; the file is refused, naming the total that lowered it.
#[test]
fn a_limit_that_would_move_back_is_refused() {
    let set = [("memory.total_bytes", 2_000_000)];
    let detail = Section::Monitor.refused(&set);
    assert!(
        detail.ends_with(
            "may not exceed monitor.limits.memory.client_bytes (2000000, lowered to fit \
             monitor.limits.memory.total_bytes)"
        ),
        "{detail}"
    );
}

/// #970 Tests: for every rule between two limits, a file that sets only one
/// side, at each end of its range, loads with the other side moved as far
/// as the rule needs, or is refused naming only that side and limits moved
/// to fit it; with both sides set and the rule broken, it is refused,
/// naming both.
#[test]
fn every_rule_between_two_limits_gives_way_or_refuses_both_set() {
    for section in [Section::Monitor, Section::Relay] {
        let ranges = section.settings();
        let range = |path: &str| ranges.iter().find(|(p, _)| *p == path).unwrap().1;
        for (lesser, greater, strict) in section.rules() {
            let gap = u64::from(strict);
            for (side, other) in [(lesser, greater), (greater, lesser)] {
                let (min, max) = range(side);
                for end in [min, max] {
                    if let Some((limits, _)) = loads_or_names_only(section, side, end) {
                        let (small, large) = (value(&limits, lesser), value(&limits, greater));
                        assert!(small + gap <= large, "{side} = {end}: {other}");
                    }
                }
            }
            let defaults = section.loads(&[]).0;
            let large = value(&defaults, greater);
            let both = [(lesser, large + 1 - gap), (greater, large)];
            let detail = section.refused(&both);
            for path in [lesser, greater] {
                assert!(detail.contains(&section.full(path)), "{detail}");
            }
        }
    }
}

/// #970 Tests: a file that sets only one limit, to the least or greatest
/// value of its range, either loads or is refused by a rule that names
/// only that limit, limits moved to fit it, and fixed sizes.
#[test]
fn every_limit_alone_at_either_end_of_its_range_loads_or_names_only_itself() {
    for section in [Section::Monitor, Section::Relay] {
        for (path, (min, max)) in section.settings() {
            for end in [min, max] {
                loads_or_names_only(section, path, end);
            }
        }
    }
}

/// One 500x200 session's mandatory allocation with a recent page of
/// `page` bytes.
fn allocation(page: u64) -> MandatoryAllocation {
    MandatoryAllocation {
        size: TerminalSize {
            cols: 500,
            rows: 200,
        },
        parser: 2_097_152,
        current_model: 4_850_887,
        recent_page: page,
    }
}

fn held(text: &str, page: u64) -> Result<Vec<Fitted>, ConfigError> {
    let config = MonitorConfig::parse(text.as_bytes()).unwrap();
    let held = config.hold(allocation(page), 16_384)?;
    Ok(held.settings().limits.fitted())
}

/// #970: for the monitor's terminal model check, a history budget, client
/// budget or total the file leaves unset rises to hold the model, fitting
/// the setting that makes the model larger; a ceiling the file set too low
/// is refused, naming the least value that works.
#[test]
fn unset_budgets_rise_to_hold_the_terminal_model() {
    let page = 700_000_000;
    let text = "monitor.limits.history.max_rows = 100000";
    let rows = "monitor.limits.history.max_rows";
    let model = page + 4_850_887 + 3_407_872;
    assert_eq!(
        held(text, page).unwrap(),
        [
            fitted("monitor.limits.memory.total_bytes", model + 2_097_152, rows),
            fitted("monitor.limits.memory.client_bytes", model, rows),
            fitted(
                "monitor.limits.memory.history_bytes_per_session",
                page,
                rows
            ),
            fitted("monitor.limits.memory.history_bytes_total", page, rows),
        ]
    );
    let text = format!("{text}\nmonitor.limits.memory.client_bytes = {page}");
    assert_eq!(
        held(&text, page),
        Err(ConfigError::Invalid(format!(
            "the current model and recent page of a 500x200 session and its client \
             library's share ({model}) may not exceed \
             monitor.limits.memory.client_bytes ({page})"
        )))
    );
}

/// #862: the monitor's event queue may not be set below 16,384 bytes, the
/// least first credit a link allows.
#[test]
fn an_event_queue_below_the_least_credit_is_refused() {
    let text = "monitor.limits.queues.event_bytes = 10000";
    assert_eq!(
        held(text, 12_115_200),
        Err(ConfigError::Invalid(
            "monitor.limits.queues.event_bytes (10000) must be at least 16384, the least \
             first credit a link allows"
                .to_owned()
        ))
    );
}

/// #1283: the monitor's `memory.queue_bytes_total`, deleted before the first
/// release, moves no limit. A client budget that held a session only because
/// the total lowered the queues is refused, naming the budget and the bytes
/// needed; with the queues themselves set as low it holds one.
#[test]
fn a_deleted_queue_total_no_longer_lets_a_small_client_budget_hold_a_session() {
    let small = "monitor.limits.memory.client_bytes = 20000000\n";
    for queued in ["", "monitor.limits.memory.queue_bytes_total = 262144"] {
        assert_eq!(
            held(&format!("{small}{queued}"), 12_115_200),
            Err(ConfigError::Invalid(
                "the current model and recent page of a 500x200 session and its client \
                 library's share (20373959) may not exceed \
                 monitor.limits.memory.client_bytes (20000000)"
                    .to_owned()
            )),
            "{queued}"
        );
    }
    let lowered = format!("{small}monitor.limits.queues.event_bytes = 262144");
    assert_eq!(held(&lowered, 12_115_200), Ok(Vec::new()));
}

/// #970 Tests: the relay's limits give way as the monitor's do: a queue
/// total the file sets past the default memory total raises it.
#[test]
fn the_relay_total_rises_to_hold_a_set_queue_total() {
    let queued = 300_000_000;
    let (limits, moved) = Section::Relay.loads(&[("memory.queue_bytes_total", queued)]);
    assert_eq!(value(&limits, "memory.total_bytes"), queued);
    assert_eq!(
        moved,
        [fitted(
            "relay.limits.memory.total_bytes",
            queued,
            "relay.limits.memory.queue_bytes_total"
        )]
    );
}

/// #970: both sides unset, after an earlier mend moved one: the other
/// follows in the same direction. A progress reserve set as large as the
/// default event queue raises it, and the normal event space then too
/// small for the default chunk raises it again, still fitting the reserve.
#[test]
fn a_limit_moved_by_one_rule_keeps_moving_the_same_way_for_the_next() {
    for section in [Section::Monitor, Section::Relay] {
        let reserve = 1_048_576;
        let (limits, moved) = section.loads(&[("queues.progress_bytes", reserve)]);
        let events = reserve + 65_536;
        assert_eq!(value(&limits, "queues.event_bytes"), events);
        let fits = section.full("queues.progress_bytes");
        let event = fitted(&section.full("queues.event_bytes"), events, &fits);
        assert!(moved.contains(&event), "{moved:?}");
    }
}

/// A client library's share small enough that a total of two million bytes
/// holds it: the rule that comes before the pull allowance's.
const SMALL_SHARE: [(&str, u64); 3] = [
    ("queues.request_bytes", 65_536),
    ("queues.event_bytes", 262_144),
    ("payload.wire_frame_bytes", 65_536),
];

/// The monitor's limits with [`SMALL_SHARE`] and `settings`.
fn with_small_share(settings: &[(&'static str, u64)]) -> Vec<(&'static str, u64)> {
    SMALL_SHARE.iter().chain(settings).copied().collect()
}

/// ADR 0023 (#1273), a new rule between limits: `memory.total_bytes` holds
/// the one pull allowance, 2,392 bytes for each 1,024 of the largest copy
/// and 8 more. A copy limit the file leaves unset falls to the largest the
/// total it sets holds, and the loader reports it; the default total holds
/// the largest limit there is, so a file that sets only the limit moves
/// nothing.
#[test]
fn an_unset_clipboard_limit_falls_to_what_a_set_total_holds() {
    let total = 2_000_000;
    let (limits, moved) =
        Section::Monitor.loads(&with_small_share(&[("memory.total_bytes", total)]));
    assert_eq!(value(&limits, "payload.clipboard_kib"), 836);
    assert_eq!((836 * 2392 + 8, 837 * 2392 + 8), (1_999_720, 2_002_112));
    assert!(moved.contains(&fitted(
        "monitor.limits.payload.clipboard_kib",
        836,
        "monitor.limits.memory.total_bytes"
    )));
    let exact = 1024 * 2392 + 8;
    for (total, moves) in [(exact, false), (exact - 1, true)] {
        let set = with_small_share(&[("memory.total_bytes", total)]);
        let (limits, moved) = Section::Monitor.loads(&set);
        let fell = moved
            .iter()
            .any(|fitted| fitted.path == "monitor.limits.payload.clipboard_kib");
        assert_eq!(fell, moves, "{total}");
        let expected = if moves { 1023 } else { 1024 };
        assert_eq!(value(&limits, "payload.clipboard_kib"), expected);
    }
    for kib in [1, 65_536] {
        let (limits, moved) = Section::Monitor.loads(&[("payload.clipboard_kib", kib)]);
        assert_eq!(value(&limits, "payload.clipboard_kib"), kib);
        assert_eq!(moved, []);
    }
}

/// ADR 0023 (#1273): a file that sets both the copy limit and a total that
/// cannot hold its pull allowance is refused, naming both with the largest
/// limit the total holds; at that limit it loads, with nothing moved for
/// it.
#[test]
fn a_set_clipboard_limit_past_what_a_set_total_holds_is_refused() {
    let both = |kib| {
        with_small_share(&[
            ("memory.total_bytes", 2_000_000),
            ("payload.clipboard_kib", kib),
        ])
    };
    assert_eq!(
        Section::Monitor.refused(&both(837)),
        "monitor.limits.payload.clipboard_kib (837) may not exceed the largest copy, in \
         units of 1024 bytes, that monitor.limits.memory.total_bytes holds with its \
         encoding for the host (2392 bytes each and 8 more) (836)"
    );
    let (limits, moved) = Section::Monitor.loads(&both(836));
    assert_eq!(value(&limits, "payload.clipboard_kib"), 836);
    assert!(
        moved
            .iter()
            .all(|fitted| fitted.path != "monitor.limits.payload.clipboard_kib")
    );
}
