//! `monitor.limits` (docs/for-humans/behaviour/monitor/operational-limits.md): eleven groups of
//! budgets, ceilings, counts and durations. Each setting is read in its native
//! type; once every group is read, each setting is checked against its range,
//! and then the groups against each other. Every refusal names the settings it
//! concerns. `Limits` exists only after both checks, and nothing outside this
//! module can change it. The monitor reads it through every accessor below but
//! [`Limits::assembly`], and checks that it holds one session's
//! [`MandatoryAllocation`]; only `exec` passes the assembly limits on, to the
//! daemon it starts, with [`Limits::clipboard`], which a monitor reads too.
use super::{ConfigError, Range, table};
use serde::{Deserialize, Serialize};

/// A positive budget or ceiling, held in a `u64` but no larger than TOML's
/// largest integer (#644).
pub(super) const POSITIVE_64: Range = Range {
    min: 1,
    max: i64::MAX as u64,
};
/// A positive count or single-item byte ceiling, held in a `u32`.
pub(super) const POSITIVE_32: Range = Range {
    min: 1,
    max: u32::MAX as u64,
};
/// A worker count, which may be zero, held in a `u32`.
pub(super) const WORKERS: Range = Range {
    min: 0,
    max: u32::MAX as u64,
};
/// Milliseconds, 1 through 3,600,000.
pub(super) const MILLIS: Range = Range {
    min: 1,
    max: 3_600_000,
};
/// A processing quantum, 1 through 50 milliseconds.
pub(super) const QUANTUM: Range = Range { min: 1, max: 50 };
/// A render ceiling, 1 through 120 frames per second.
pub(super) const FPS: Range = Range { min: 1, max: 120 };
/// A jitter percentage, 0 through 50.
pub(super) const PERCENT: Range = Range { min: 0, max: 50 };
/// The client library's own instance allocation, which its share of
/// `memory.client_bytes` holds beside its queues and one wire frame: this
/// release's qualified `instance_bytes` (#119).
const LIBRARY_INSTANCE_BYTES: u64 = 1_048_576;

/// The section that holds the monitor's limits.
const MONITOR: &str = "monitor.limits";
/// The section that holds the relay's limits (spec #488).
const RELAY: &str = "relay.limits";

/// What names the client library's share of a client's memory in the
/// refusals of `section`.
fn library_share_name(section: &str) -> String {
    format!(
        "the client library's share ({section}.queues.request_bytes + \
         {section}.queues.event_bytes + {section}.payload.wire_frame_bytes + \
         its 1048576-byte instance allocation)"
    )
}

/// The largest clipboard copy, in units of 1,024 bytes: 1 through 65,536
/// (ADR 0023).
pub(super) const CLIPBOARD_KIB: Range = Range {
    min: 1,
    max: 65_536,
};

/// Local history rows, 200 through 100,000.
pub(super) const HISTORY_ROWS: Range = Range {
    min: 200,
    max: 100_000,
};

/// Tracked allocation budgets; every sub-budget is part of the total.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Memory {
    total_bytes: u64,
    client_bytes: u64,
    history_bytes_per_session: u64,
    history_bytes_total: u64,
}

impl Default for Memory {
    fn default() -> Self {
        Self {
            total_bytes: 603_979_776,
            client_bytes: 67_174_400,
            history_bytes_per_session: 16_777_216,
            history_bytes_total: 268_435_456,
        }
    }
}

/// The monitor's local history; never the daemon's `scrollback.max_rows`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct History {
    max_rows: u32,
}

impl Default for History {
    fn default() -> Self {
        Self { max_rows: 10_000 }
    }
}

/// Reservations for threads, descriptors and loaded releases.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Resources {
    stack_bytes: u64,
    max_workers_per_client: u32,
    descriptors_per_client: u32,
    descriptors_per_load: u32,
    descriptor_headroom: u32,
    release_bytes: u64,
}

impl Default for Resources {
    fn default() -> Self {
        Self {
            stack_bytes: 2_097_152,
            max_workers_per_client: 2,
            descriptors_per_client: 12,
            descriptors_per_load: 12,
            descriptor_headroom: 64,
            release_bytes: 67_108_864,
        }
    }
}

/// Per-client queues; each progress reserve sits inside its event allowance.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Queues {
    request_bytes: u64,
    request_records: u32,
    event_bytes: u64,
    event_records: u32,
    progress_bytes: u64,
    progress_records: u32,
    deliveries: u32,
    operations: u32,
}

impl Default for Queues {
    fn default() -> Self {
        Self {
            request_bytes: 262_144,
            request_records: 64,
            event_bytes: 1_048_576,
            event_records: 1024,
            progress_bytes: 65_536,
            progress_records: 32,
            deliveries: 8,
            operations: 16,
        }
    }
}

/// Display and input chunks, and what one delivery drains.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Transfer {
    chunk_bytes: u32,
    drain_records: u32,
    drain_payload_bytes: u64,
}

impl Default for Transfer {
    fn default() -> Self {
        Self {
            chunk_bytes: 65_536,
            drain_records: 64,
            drain_payload_bytes: 65_536,
        }
    }
}

/// The monitor's frame, record and text ceilings, the session daemon's
/// notification assembly limits, which `exec` passes on, and the largest
/// clipboard copy, which `exec` passes on and a monitor pulls.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Payload {
    wire_frame_bytes: u32,
    metadata_record_bytes: u32,
    title_bytes: u32,
    notification_title_bytes: u32,
    notification_body_bytes: u32,
    assembly_records: u32,
    assembly_bytes: u64,
    clipboard_kib: u32,
}

impl Default for Payload {
    fn default() -> Self {
        Self {
            wire_frame_bytes: 1_048_576,
            metadata_record_bytes: 16_384,
            title_bytes: 4096,
            notification_title_bytes: 4096,
            notification_body_bytes: 8192,
            assembly_records: 32,
            assembly_bytes: 65_536,
            clipboard_kib: 1024,
        }
    }
}

impl Payload {
    /// The ceilings the relay's limits share.
    fn shared(&self) -> SharedPayload {
        SharedPayload {
            wire_frame_bytes: self.wire_frame_bytes,
            metadata_record_bytes: self.metadata_record_bytes,
            title_bytes: self.title_bytes,
            notification_title_bytes: self.notification_title_bytes,
            notification_body_bytes: self.notification_body_bytes,
        }
    }
}

/// The ceilings the monitor and the relay share: every one the client
/// library is made with.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct SharedPayload {
    wire_frame_bytes: u32,
    metadata_record_bytes: u32,
    title_bytes: u32,
    notification_title_bytes: u32,
    notification_body_bytes: u32,
}

impl Default for SharedPayload {
    fn default() -> Self {
        Payload::default().shared()
    }
}

/// The monitor's concurrent probes, release loads and client starts.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Scheduling {
    probes: u32,
    loads: u32,
    starts: u32,
    newer_start_burst: u32,
}

impl Default for Scheduling {
    fn default() -> Self {
        Self {
            probes: 8,
            loads: 2,
            starts: 8,
            newer_start_burst: 8,
        }
    }
}

impl Scheduling {
    /// The bound the relay's limits share.
    fn shared(&self) -> SharedScheduling {
        SharedScheduling {
            probes: self.probes,
        }
    }
}

/// The one scheduling bound the monitor and the relay share: discovery's
/// probes. The lanes of loads and starts are the monitor's.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct SharedScheduling {
    probes: u32,
}

impl Default for SharedScheduling {
    fn default() -> Self {
        Scheduling::default().shared()
    }
}

/// Discovery passes and the metadata they read.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Discovery {
    pass_ms: u32,
    batch_records: u32,
    batch_bytes: u64,
    metadata_file_bytes: u64,
    metadata_depth: u32,
}

impl Default for Discovery {
    fn default() -> Self {
        Self {
            pass_ms: 30_000,
            batch_records: 128,
            batch_bytes: 1_048_576,
            metadata_file_bytes: 262_144,
            metadata_depth: 32,
        }
    }
}

/// The monitor's progress deadlines.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Deadlines {
    load_ms: u32,
    start_ms: u32,
    operation_ms: u32,
    kill_ms: u32,
    restoration_stall_ms: u32,
    restoration_total_ms: u32,
    delivery_stall_ms: u32,
    leave_ms: u32,
    cleanup_ms: u32,
    shutdown_ms: u32,
    final_host_ms: u32,
    assembly_ms: u32,
}

impl Default for Deadlines {
    fn default() -> Self {
        Self {
            load_ms: 10_000,
            start_ms: 10_000,
            operation_ms: 5000,
            kill_ms: 10_000,
            restoration_stall_ms: 5000,
            restoration_total_ms: 60_000,
            delivery_stall_ms: 5000,
            leave_ms: 5000,
            cleanup_ms: 10_000,
            shutdown_ms: 10_000,
            final_host_ms: 1000,
            assembly_ms: 5000,
        }
    }
}

impl Deadlines {
    /// The deadlines the relay's limits share.
    fn shared(&self) -> SharedDeadlines {
        SharedDeadlines {
            start_ms: self.start_ms,
            operation_ms: self.operation_ms,
            kill_ms: self.kill_ms,
            restoration_stall_ms: self.restoration_stall_ms,
            restoration_total_ms: self.restoration_total_ms,
            delivery_stall_ms: self.delivery_stall_ms,
            leave_ms: self.leave_ms,
            cleanup_ms: self.cleanup_ms,
        }
    }
}

/// The deadlines the monitor and the relay share: every one the client
/// library is made with. A relay's limit on stopping is no setting (#1278).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct SharedDeadlines {
    start_ms: u32,
    operation_ms: u32,
    kill_ms: u32,
    restoration_stall_ms: u32,
    restoration_total_ms: u32,
    delivery_stall_ms: u32,
    leave_ms: u32,
    cleanup_ms: u32,
}

impl Default for SharedDeadlines {
    fn default() -> Self {
        Deadlines::default().shared()
    }
}

/// Passive retry backoff.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Retry {
    initial_ms: u32,
    cap_ms: u32,
    jitter_percent: u32,
    admission_ms: u32,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            initial_ms: 1000,
            cap_ms: 30_000,
            jitter_percent: 20,
            admission_ms: 1000,
        }
    }
}

/// Rendering, work quanta and search.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Ui {
    fps: u32,
    client_quantum_ms: u32,
    background_quantum_ms: u32,
    search_bytes: u64,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            fps: 30,
            client_quantum_ms: 2,
            background_quantum_ms: 8,
            search_bytes: 4096,
        }
    }
}

/// Every group as read, before its settings are checked against their ranges
/// and against each other.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Groups {
    #[serde(deserialize_with = "table")]
    memory: Memory,
    #[serde(deserialize_with = "table")]
    history: History,
    #[serde(deserialize_with = "table")]
    resources: Resources,
    #[serde(deserialize_with = "table")]
    queues: Queues,
    #[serde(deserialize_with = "table")]
    transfer: Transfer,
    #[serde(deserialize_with = "table")]
    payload: Payload,
    #[serde(deserialize_with = "table")]
    scheduling: Scheduling,
    #[serde(deserialize_with = "table")]
    discovery: Discovery,
    #[serde(deserialize_with = "table")]
    deadlines: Deadlines,
    #[serde(deserialize_with = "table")]
    retry: Retry,
    #[serde(deserialize_with = "table")]
    ui: Ui,
}

/// `monitor.limits`: the groups, once every setting is within its range and
/// every limit the file leaves unset has given way to the limits it sets
/// (#970), so that all are consistent; and how they gave way.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(try_from = "Read<Groups>")]
pub struct Limits(Groups, Fitting);

/// The effective values, in the file's own shape.
impl Serialize for Limits {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// What the monitor's own discovery passes read from `monitor.limits`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DiscoveryLimits {
    /// `scheduling.probes`: the most hello probes in flight.
    pub probes: u32,
    pub pass_ms: u32,
    pub batch_records: u32,
    pub batch_bytes: u64,
    pub metadata_file_bytes: u64,
    pub metadata_depth: u32,
}

/// What bounds each session's terminal model in the monitor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ModelLimits {
    /// Allocation capacity for the model and its staged restoration.
    pub bytes: u64,
    /// `history.max_rows`.
    pub history_rows: u32,
}

/// The client supervisor's bounded lanes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Lanes {
    /// `scheduling.loads`: release loads at once.
    pub loads: u32,
    /// `scheduling.starts`: client starts at once.
    pub starts: u32,
    /// `scheduling.newer_start_burst`: newer first starts before the oldest
    /// waiting one gets a turn (#120).
    pub newer_start_burst: u32,
    /// `deadlines.load_ms`: past it a load still running is reported as
    /// loading slowly, never aborted (owner decision on #120).
    pub load_ms: u32,
    /// `deadlines.shutdown_ms`: how long clients may take to shut down.
    pub shutdown_ms: u32,
    /// `deadlines.final_host_ms`: how long the final host restoration and
    /// diagnostics may take after it.
    pub final_host_ms: u32,
}

/// What admission reserves before each release load and each instance's
/// create, and against what (#120): the configured reservations
/// (`resources`), which the greater qualified requirement of a loaded
/// release raises, within `memory.total_bytes`, and the reconsideration
/// interval `retry.admission_ms`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Admission {
    /// `memory.total_bytes`: every reservation consumes it.
    pub total_bytes: u64,
    /// `resources.stack_bytes`: each owner, worker and load thread's stack.
    pub stack_bytes: u64,
    /// `resources.max_workers_per_client`: never raised for a release.
    pub max_workers_per_client: u32,
    /// `resources.descriptors_per_client`.
    pub descriptors_per_client: u32,
    /// `resources.descriptors_per_load`.
    pub descriptors_per_load: u32,
    /// `resources.descriptor_headroom`: descriptors left to the rest of the
    /// monitor below the operating system's limit.
    pub descriptor_headroom: u32,
    /// `resources.release_bytes`.
    pub release_bytes: u64,
    /// `retry.admission_ms`: the most often a blocked row or release is
    /// reconsidered.
    pub admission_ms: u32,
}

/// The monitor's passive retry backoff (`retry`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Backoff {
    /// `retry.initial_ms`: the first delay.
    pub initial_ms: u32,
    /// `retry.cap_ms`: no delay is longer.
    pub cap_ms: u32,
    /// `retry.jitter_percent`: each delay varies by up to this much.
    pub jitter_percent: u32,
}

/// The monitor's own memory budgets (`memory`) its pressure policy keeps
/// to (#119).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemoryLimits {
    /// `memory.total_bytes`: everything the monitor tracks.
    pub total_bytes: u64,
    /// `memory.history_bytes_per_session`: one session's history.
    pub history_bytes_per_session: u64,
    /// `memory.history_bytes_total`: every session's history together.
    pub history_bytes_total: u64,
}

/// The monitor UI's cadence (`ui`): frames a second and the work quanta.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cadence {
    /// `ui.fps`: the most frames painted a second.
    pub fps: u32,
    /// `ui.client_quantum_ms`: one client's work at a turn.
    pub client_quantum_ms: u32,
    /// `ui.background_quantum_ms`: all clients' work at one UI turn.
    pub background_quantum_ms: u32,
}

impl Limits {
    /// The effective `cm1_limits` of every library instance, each field from
    /// the setting the native contract names. `client_bytes` is the
    /// library's share of `memory.client_bytes`: its request and event
    /// queues, one wire frame and its instance allocation; the session's
    /// terminal model takes the rest ([`Limits::model`]), never a second
    /// allowance (#119).
    pub fn library(&self) -> crate::native::Limits {
        self.0.shared().library()
    }

    pub fn discovery(&self) -> DiscoveryLimits {
        self.0.shared().discovery()
    }

    /// Each session's terminal model: `memory.client_bytes` less the
    /// client library's share ([`Limits::library`]), with its staged
    /// restoration, and `history.max_rows` rows.
    pub fn model(&self) -> ModelLimits {
        ModelLimits {
            bytes: self.0.memory.client_bytes - self.0.shared().library_share(),
            history_rows: self.0.history.max_rows,
        }
    }

    pub fn retry(&self) -> Backoff {
        let Retry {
            initial_ms,
            cap_ms,
            jitter_percent,
            ..
        } = self.0.retry;
        Backoff {
            initial_ms,
            cap_ms,
            jitter_percent,
        }
    }

    pub fn memory(&self) -> MemoryLimits {
        let Memory {
            total_bytes,
            history_bytes_per_session,
            history_bytes_total,
            ..
        } = self.0.memory;
        MemoryLimits {
            total_bytes,
            history_bytes_per_session,
            history_bytes_total,
        }
    }

    pub fn cadence(&self) -> Cadence {
        let Ui {
            fps,
            client_quantum_ms,
            background_quantum_ms,
            ..
        } = self.0.ui;
        Cadence {
            fps,
            client_quantum_ms,
            background_quantum_ms,
        }
    }

    /// `ui.search_bytes`: the most UTF-8 bytes the selector's search holds.
    pub fn search_bytes(&self) -> u64 {
        self.0.ui.search_bytes
    }

    pub fn lanes(&self) -> Lanes {
        Lanes {
            loads: self.0.scheduling.loads,
            starts: self.0.scheduling.starts,
            newer_start_burst: self.0.scheduling.newer_start_burst,
            load_ms: self.0.deadlines.load_ms,
            shutdown_ms: self.0.deadlines.shutdown_ms,
            final_host_ms: self.0.deadlines.final_host_ms,
        }
    }

    /// Each limit the file leaves unset that gave way to a setting it sets
    /// (#970), with its value in use and the setting it fits, in the order
    /// of the groups.
    pub fn fitted(&self) -> Vec<Fitted> {
        fit::moves(&self.0, &self.1)
    }

    pub fn admission(&self) -> Admission {
        let Groups { memory, retry, .. } = self.0;
        self.0
            .shared()
            .admission(memory.total_bytes, retry.admission_ms)
    }
}

impl TryFrom<Read<Groups>> for Limits {
    type Error = String;

    fn try_from(read: Read<Groups>) -> Result<Self, String> {
        fit::fitted(read).map(|(groups, fitting)| Self(groups, fitting))
    }
}

/// The setting at `group.field` of the groups in scope, named by its path
/// under `section`, so that no message can name a setting other than the
/// one it reads.
macro_rules! named {
    ($section:expr, $group:ident . $field:ident) => {
        Named::limit(
            format!("{}.{}.{}", $section, stringify!($group), stringify!($field)),
            u64::from($group.$field),
        )
    };
}

/// The refusal of the first setting of `ranges` outside its range, in
/// their order.
fn out_of_range(ranges: impl IntoIterator<Item = (Named, Range)>) -> Option<String> {
    ranges
        .into_iter()
        .find_map(|(setting, range)| range.refusal(&setting.name, setting.value))
}

// Declared after `named!`, which they use.
mod assembly;
mod checks;
mod clipboard;
mod fit;
mod relay;

pub use assembly::{Assembly, MandatoryAllocation};
pub use clipboard::ClipboardLimit;
pub use fit::Fitted;
use fit::{Fitting, Limited, Named, Read, Rule, at_least, at_most, below};
pub use relay::RelayLimits;

/// The limits the monitor's section and the relay's share, with the same
/// field names, defaults and validation (resolution #412, item 5): what
/// each client library instance is made from, its admission and discovery.
/// The relay has no other limit but its memory budgets (#1283).
#[derive(Clone, Copy)]
struct Shared {
    resources: Resources,
    queues: Queues,
    transfer: Transfer,
    payload: SharedPayload,
    scheduling: SharedScheduling,
    discovery: Discovery,
    deadlines: SharedDeadlines,
}
