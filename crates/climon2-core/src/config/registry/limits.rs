//! `monitor.limits` and `relay.limits`
//! (docs/for-humans/behaviour/monitor/operational-limits.md). The groups
//! the two share are declared once, in [`shared!`], and placed under both
//! prefixes; each limit is its own setting.
use super::{Artefact, Given, Setting};
use crate::config::limits::{
    CLIPBOARD_KIB, FPS, HISTORY_ROWS, MILLIS, PERCENT, POSITIVE_32, POSITIVE_64, QUANTUM, WORKERS,
};

/// What the two monitors alone are handed: what their limits return.
const MONITOR: Given = &[Artefact::Monitor, Artefact::WebMonitor];
/// What the relay alone is handed: what its limits return.
const RELAY: Given = &[Artefact::Relay];
/// What the session daemon is handed for assembling notifications.
const ASSEMBLY: Given = &[
    Artefact::Cli,
    Artefact::SessionDaemon,
    Artefact::Monitor,
    Artefact::WebMonitor,
];

/// What the session daemon is handed for the largest clipboard copy, which
/// the two monitors read too.
const CLIPBOARD: Given = &[
    Artefact::Cli,
    Artefact::SessionDaemon,
    Artefact::Monitor,
    Artefact::WebMonitor,
];

/// The monitor's own groups before the shared ones: `memory` and
/// `history`.
pub(super) const MONITOR_FIRST: [Setting; 5] = [
    Setting::integer(
        "monitor.limits.memory.total_bytes",
        POSITIVE_64,
        603_979_776,
        "Most memory the monitor tracks in all, in bytes.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.memory.client_bytes",
        POSITIVE_64,
        67_174_400,
        "Memory for each session: its client library and terminal model, in bytes.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.memory.history_bytes_per_session",
        POSITIVE_64,
        16_777_216,
        "Most memory one session's local history may use, in bytes.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.memory.history_bytes_total",
        POSITIVE_64,
        268_435_456,
        "Most memory every session's local history may use together, in bytes.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.history.max_rows",
        HISTORY_ROWS,
        10_000,
        "Rows of local history the monitor keeps for each session.",
    )
    .to(MONITOR),
];

/// The groups the monitor and the relay share, under `$prefix`, with the
/// same names, defaults and ranges (resolution #412, item 5). Each setting is
/// handed to `$own`, the program that reads the section, or, for a limit in
/// `cm1_limits`, to `$library`. `payload`, `scheduling` and `deadlines` end
/// with the settings the section alone has in them.
macro_rules! shared {
    (
        $prefix:literal, $own:expr, $library:expr,
        payload: [$($payload:expr),*],
        scheduling: [$($scheduling:expr),*],
        deadlines: [$($deadlines:expr),*]
    ) => {
        [
            Setting::integer(
                concat!($prefix, ".resources.stack_bytes"),
                POSITIVE_64,
                2_097_152,
                "Stack reserved for each owner, worker and load thread, in bytes.",
            )
            .to($own),
            Setting::integer(
                concat!($prefix, ".resources.max_workers_per_client"),
                WORKERS,
                2,
                "Most worker threads a client may run.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".resources.descriptors_per_client"),
                POSITIVE_32,
                12,
                "File descriptors reserved for each client.",
            )
            .to($own),
            Setting::integer(
                concat!($prefix, ".resources.descriptors_per_load"),
                POSITIVE_32,
                12,
                "File descriptors reserved for each release load.",
            )
            .to($own),
            Setting::integer(
                concat!($prefix, ".resources.descriptor_headroom"),
                POSITIVE_32,
                64,
                "File descriptors left free below the operating system's limit.",
            )
            .to($own),
            Setting::integer(
                concat!($prefix, ".resources.release_bytes"),
                POSITIVE_64,
                67_108_864,
                "Memory reserved for each newly opened release, in bytes.",
            )
            .to($own),
            Setting::integer(
                concat!($prefix, ".queues.request_bytes"),
                POSITIVE_64,
                262_144,
                "Most bytes of requests queued for one client.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".queues.request_records"),
                POSITIVE_32,
                64,
                "Most requests queued for one client.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".queues.event_bytes"),
                POSITIVE_64,
                1_048_576,
                "Most bytes of events queued or being delivered for one client.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".queues.event_records"),
                POSITIVE_32,
                1024,
                "Most events queued or being delivered for one client.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".queues.progress_bytes"),
                POSITIVE_64,
                65_536,
                "Bytes of the event allowance kept for progress events.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".queues.progress_records"),
                POSITIVE_32,
                32,
                "Events of the event allowance kept for progress events.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".queues.deliveries"),
                POSITIVE_32,
                8,
                "Most deliveries outstanding for one client.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".queues.operations"),
                POSITIVE_32,
                16,
                "Most ordinary operations outstanding for one client.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".transfer.chunk_bytes"),
                POSITIVE_32,
                65_536,
                "Most bytes in one chunk of display output or input.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".transfer.drain_records"),
                POSITIVE_32,
                64,
                "Most events one delivery drains.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".transfer.drain_payload_bytes"),
                POSITIVE_64,
                65_536,
                "Most payload bytes one delivery drains.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".payload.wire_frame_bytes"),
                POSITIVE_32,
                1_048_576,
                "Largest frame sent to or received from a daemon, in bytes.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".payload.metadata_record_bytes"),
                POSITIVE_32,
                16_384,
                "Largest session metadata record, in bytes.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".payload.title_bytes"),
                POSITIVE_32,
                4096,
                "Longest session title, in UTF-8 bytes.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".payload.notification_title_bytes"),
                POSITIVE_32,
                4096,
                "Longest notification title, in UTF-8 bytes.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".payload.notification_body_bytes"),
                POSITIVE_32,
                8192,
                "Longest notification body, in UTF-8 bytes.",
            )
            .to($library),
            $($payload,)*
            Setting::integer(
                concat!($prefix, ".scheduling.probes"),
                POSITIVE_32,
                8,
                "Most hello probes in flight at once.",
            )
            .to($own),
            $($scheduling,)*
            Setting::integer(
                concat!($prefix, ".discovery.pass_ms"),
                MILLIS,
                30_000,
                "Milliseconds between discovery passes.",
            )
            .to($own),
            Setting::integer(
                concat!($prefix, ".discovery.batch_records"),
                POSITIVE_32,
                128,
                "Most sessions one discovery batch reads.",
            )
            .to($own),
            Setting::integer(
                concat!($prefix, ".discovery.batch_bytes"),
                POSITIVE_64,
                1_048_576,
                "Most bytes one discovery batch reads.",
            )
            .to($own),
            Setting::integer(
                concat!($prefix, ".discovery.metadata_file_bytes"),
                POSITIVE_64,
                262_144,
                "Largest session metadata file discovery reads, in bytes.",
            )
            .to($own),
            Setting::integer(
                concat!($prefix, ".discovery.metadata_depth"),
                POSITIVE_32,
                32,
                "Deepest nesting discovery accepts in a session metadata file.",
            )
            .to($own),
            Setting::integer(
                concat!($prefix, ".deadlines.start_ms"),
                MILLIS,
                10_000,
                "Milliseconds a client may take to start and read its first metadata.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".deadlines.operation_ms"),
                MILLIS,
                5000,
                "Milliseconds an ordinary operation may take.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".deadlines.kill_ms"),
                MILLIS,
                10_000,
                "Milliseconds a kill may take to report its outcome.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".deadlines.restoration_stall_ms"),
                MILLIS,
                5000,
                "Milliseconds a screen restoration may go without progress.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".deadlines.restoration_total_ms"),
                MILLIS,
                60_000,
                "Milliseconds a screen restoration may take in all.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".deadlines.delivery_stall_ms"),
                MILLIS,
                5000,
                "Milliseconds a delivery may go without being drained or released.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".deadlines.leave_ms"),
                MILLIS,
                5000,
                "Milliseconds a daemon may take to answer a Leave.",
            )
            .to($library),
            Setting::integer(
                concat!($prefix, ".deadlines.cleanup_ms"),
                MILLIS,
                10_000,
                "Milliseconds a client instance may take to clean up.",
            )
            .to($library),
            $($deadlines,)*
        ]
    };
}

/// The groups the two sections share, with the monitor's own settings in
/// them.
pub(super) const MONITOR_SHARED: [Setting; 46] = shared!(
    "monitor.limits",
    MONITOR,
    &[
        Artefact::ClientLibrary,
        Artefact::Monitor,
        Artefact::WebMonitor
    ],
    payload: [
        Setting::integer(
            "monitor.limits.payload.assembly_records",
            POSITIVE_32,
            32,
            "Most notifications a session daemon assembles at once.",
        )
        .to(ASSEMBLY),
        Setting::integer(
            "monitor.limits.payload.assembly_bytes",
            POSITIVE_64,
            65_536,
            "Most bytes a session daemon holds for notifications it assembles.",
        )
        .to(ASSEMBLY),
        Setting::integer(
            "monitor.limits.payload.clipboard_kib",
            CLIPBOARD_KIB,
            1024,
            "Largest clipboard copy a new session holds and a monitor fetches, in units of 1024 bytes.",
        )
        .to(CLIPBOARD)
    ],
    scheduling: [
        Setting::integer(
            "monitor.limits.scheduling.loads",
            POSITIVE_32,
            2,
            "Most release loads at once.",
        )
        .to(MONITOR),
        Setting::integer(
            "monitor.limits.scheduling.starts",
            POSITIVE_32,
            8,
            "Most client starts at once.",
        )
        .to(MONITOR),
        Setting::integer(
            "monitor.limits.scheduling.newer_start_burst",
            POSITIVE_32,
            8,
            "Newer client starts allowed before the oldest waiting one gets a turn.",
        )
        .to(MONITOR)
    ],
    deadlines: [
        Setting::integer(
            "monitor.limits.deadlines.load_ms",
            MILLIS,
            10_000,
            "Milliseconds before a release load still running is reported as slow.",
        )
        .to(MONITOR),
        Setting::integer(
            "monitor.limits.deadlines.shutdown_ms",
            MILLIS,
            10_000,
            "Milliseconds every client may take to shut down.",
        )
        .to(MONITOR),
        Setting::integer(
            "monitor.limits.deadlines.final_host_ms",
            MILLIS,
            1000,
            "Milliseconds after shutdown for the last restoration and diagnostics.",
        )
        .to(MONITOR),
        Setting::integer(
            "monitor.limits.deadlines.assembly_ms",
            MILLIS,
            5000,
            "Milliseconds a session daemon keeps a notification it is assembling.",
        )
        .to(ASSEMBLY)
    ]
);

/// The monitor's own groups after the shared ones: `retry` and `ui`.
pub(super) const MONITOR_LAST: [Setting; 8] = [
    Setting::integer(
        "monitor.limits.retry.initial_ms",
        MILLIS,
        1000,
        "Milliseconds before the first passive retry.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.retry.cap_ms",
        MILLIS,
        30_000,
        "Longest delay between passive retries, in milliseconds.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.retry.jitter_percent",
        PERCENT,
        20,
        "How much each retry delay varies, in percent.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.retry.admission_ms",
        MILLIS,
        1000,
        "Least milliseconds between reconsidering work admission blocked.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.ui.fps",
        FPS,
        30,
        "Most frames the monitor draws a second.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.ui.client_quantum_ms",
        QUANTUM,
        2,
        "Milliseconds of one client's work at a turn.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.ui.background_quantum_ms",
        QUANTUM,
        8,
        "Milliseconds of every client's work in one interface turn.",
    )
    .to(MONITOR),
    Setting::integer(
        "monitor.limits.ui.search_bytes",
        POSITIVE_64,
        4096,
        "Longest search in the session list, in UTF-8 bytes.",
    )
    .to(MONITOR),
];

/// The relay's own memory budgets, before the shared groups.
pub(super) const RELAY_MEMORY: [Setting; 2] = [
    Setting::integer(
        "relay.limits.memory.total_bytes",
        POSITIVE_64,
        268_435_456,
        "Most memory the relay tracks in all, in bytes.",
    )
    .to(RELAY),
    Setting::integer(
        "relay.limits.memory.queue_bytes_total",
        POSITIVE_64,
        67_108_864,
        "Most memory every client's queues may use together, in bytes.",
    )
    .to(RELAY),
];

pub(super) const RELAY_SHARED: [Setting; 36] = shared!(
    "relay.limits",
    RELAY,
    &[Artefact::ClientLibrary, Artefact::Relay],
    payload: [],
    scheduling: [],
    deadlines: []
);
