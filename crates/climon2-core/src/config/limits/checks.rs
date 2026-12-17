//! How the groups are checked and read: the groups the monitor's and the
//! relay's limits share, their ranges and rules and what the client
//! library and discovery take from them, then `monitor.limits` as a whole.
use super::{
    Admission, DiscoveryLimits, FPS, Groups, HELD_COPY_BYTES, HISTORY_ROWS, LIBRARY_INSTANCE_BYTES,
    Limited, MILLIS, MONITOR, Named, PERCENT, POSITIVE_32, POSITIVE_64, QUANTUM, Range, Rule,
    Shared, WORKERS, at_most, below, library_share_name,
};

impl Shared {
    /// The client library's share of a client's memory: its request and
    /// event queues, one wire frame and its instance allocation, what #99's
    /// create requires; saturating, so an oversized share is refused.
    pub(super) fn library_share(&self) -> u64 {
        [
            self.queues.request_bytes,
            self.queues.event_bytes,
            self.payload.wire_frame_bytes.into(),
            LIBRARY_INSTANCE_BYTES,
        ]
        .into_iter()
        .fold(0, u64::saturating_add)
    }

    /// The settings, named under `section`, that make up the client
    /// library's share.
    pub(super) fn library_causes(&self, section: &str) -> Vec<String> {
        let Self {
            queues, payload, ..
        } = self;
        [
            named!(section, queues.request_bytes),
            named!(section, queues.event_bytes),
            named!(section, payload.wire_frame_bytes),
        ]
        .map(|named| named.name)
        .to_vec()
    }

    /// The effective `cm1_limits` of every library instance, each field
    /// from the setting the native contract names; `client_bytes` is the
    /// library's share.
    pub(super) fn library(&self) -> crate::native::Limits {
        let Self {
            resources,
            queues,
            transfer,
            payload,
            deadlines,
            ..
        } = *self;
        crate::native::Limits {
            client_bytes: self.library_share(),
            request_bytes: queues.request_bytes,
            event_bytes: queues.event_bytes,
            progress_bytes: queues.progress_bytes,
            drain_payload_bytes: transfer.drain_payload_bytes,
            request_records: queues.request_records,
            event_records: queues.event_records,
            progress_records: queues.progress_records,
            deliveries: queues.deliveries,
            operations: queues.operations,
            chunk_bytes: transfer.chunk_bytes,
            drain_records: transfer.drain_records,
            wire_frame_bytes: payload.wire_frame_bytes,
            metadata_record_bytes: payload.metadata_record_bytes,
            title_bytes: payload.title_bytes,
            notification_title_bytes: payload.notification_title_bytes,
            notification_body_bytes: payload.notification_body_bytes,
            max_workers: resources.max_workers_per_client,
            operation_ms: deadlines.operation_ms,
            kill_ms: deadlines.kill_ms,
            restoration_stall_ms: deadlines.restoration_stall_ms,
            restoration_total_ms: deadlines.restoration_total_ms,
            delivery_stall_ms: deadlines.delivery_stall_ms,
            leave_ms: deadlines.leave_ms,
            cleanup_ms: deadlines.cleanup_ms,
            start_ms: deadlines.start_ms,
            reserved: 0,
        }
    }

    pub(super) fn discovery(&self) -> DiscoveryLimits {
        let Self {
            scheduling,
            discovery,
            ..
        } = *self;
        DiscoveryLimits {
            probes: scheduling.probes,
            pass_ms: discovery.pass_ms,
            batch_records: discovery.batch_records,
            batch_bytes: discovery.batch_bytes,
            metadata_file_bytes: discovery.metadata_file_bytes,
            metadata_depth: discovery.metadata_depth,
        }
    }

    /// What admission reserves against `total_bytes`, reconsidered every
    /// `admission_ms`.
    pub(super) fn admission(&self, total_bytes: u64, admission_ms: u32) -> Admission {
        let resources = self.resources;
        Admission {
            total_bytes,
            stack_bytes: resources.stack_bytes,
            max_workers_per_client: resources.max_workers_per_client,
            descriptors_per_client: resources.descriptors_per_client,
            descriptors_per_load: resources.descriptors_per_load,
            descriptor_headroom: resources.descriptor_headroom,
            release_bytes: resources.release_bytes,
            admission_ms,
        }
    }

    /// Every setting of these groups, named under `section`, with its
    /// range, in the order of the groups.
    pub(super) fn ranges(&self, section: &str) -> Vec<(Named, Range)> {
        let Self {
            resources,
            queues,
            transfer,
            payload,
            scheduling,
            discovery,
            deadlines,
        } = self;
        vec![
            (named!(section, resources.stack_bytes), POSITIVE_64),
            (named!(section, resources.max_workers_per_client), WORKERS),
            (
                named!(section, resources.descriptors_per_client),
                POSITIVE_32,
            ),
            (named!(section, resources.descriptors_per_load), POSITIVE_32),
            (named!(section, resources.descriptor_headroom), POSITIVE_32),
            (named!(section, resources.release_bytes), POSITIVE_64),
            (named!(section, queues.request_bytes), POSITIVE_64),
            (named!(section, queues.request_records), POSITIVE_32),
            (named!(section, queues.event_bytes), POSITIVE_64),
            (named!(section, queues.event_records), POSITIVE_32),
            (named!(section, queues.progress_bytes), POSITIVE_64),
            (named!(section, queues.progress_records), POSITIVE_32),
            (named!(section, queues.deliveries), POSITIVE_32),
            (named!(section, queues.operations), POSITIVE_32),
            (named!(section, transfer.chunk_bytes), POSITIVE_32),
            (named!(section, transfer.drain_records), POSITIVE_32),
            (named!(section, transfer.drain_payload_bytes), POSITIVE_64),
            (named!(section, payload.wire_frame_bytes), POSITIVE_32),
            (named!(section, payload.metadata_record_bytes), POSITIVE_32),
            (named!(section, payload.title_bytes), POSITIVE_32),
            (
                named!(section, payload.notification_title_bytes),
                POSITIVE_32,
            ),
            (
                named!(section, payload.notification_body_bytes),
                POSITIVE_32,
            ),
            (named!(section, scheduling.probes), POSITIVE_32),
            (named!(section, discovery.pass_ms), MILLIS),
            (named!(section, discovery.batch_records), POSITIVE_32),
            (named!(section, discovery.batch_bytes), POSITIVE_64),
            (named!(section, discovery.metadata_file_bytes), POSITIVE_64),
            (named!(section, discovery.metadata_depth), POSITIVE_32),
            (named!(section, deadlines.start_ms), MILLIS),
            (named!(section, deadlines.operation_ms), MILLIS),
            (named!(section, deadlines.kill_ms), MILLIS),
            (named!(section, deadlines.restoration_stall_ms), MILLIS),
            (named!(section, deadlines.restoration_total_ms), MILLIS),
            (named!(section, deadlines.delivery_stall_ms), MILLIS),
            (named!(section, deadlines.leave_ms), MILLIS),
            (named!(section, deadlines.cleanup_ms), MILLIS),
        ]
    }

    /// The settings `section` names that fit a total, `total`.
    pub(super) fn within(&self, section: &str, total: &Named) -> [Rule; 5] {
        let Self {
            resources,
            transfer,
            discovery,
            ..
        } = self;
        [
            at_most(&named!(section, resources.stack_bytes), total),
            at_most(&named!(section, resources.release_bytes), total),
            at_most(&named!(section, transfer.drain_payload_bytes), total),
            at_most(&named!(section, discovery.batch_bytes), total),
            at_most(&named!(section, discovery.metadata_file_bytes), total),
        ]
    }

    /// The rules between one client's queues, transfers and payloads,
    /// named under `section`, in this order: progress reserves leave room
    /// for ordinary work; the largest chunk fits one request, the ordinary
    /// event capacity and one delivery, and the largest metadata record
    /// fits the reserve, that capacity and one delivery.
    pub(super) fn flow(&self, section: &str) -> [Rule; 8] {
        let Self {
            queues,
            transfer,
            payload,
            ..
        } = self;
        let request = named!(section, queues.request_bytes);
        let events = named!(section, queues.event_bytes);
        let reserve = named!(section, queues.progress_bytes);
        let ordinary = Named::less(&events, &reserve);
        let chunk = named!(section, transfer.chunk_bytes);
        let delivery = named!(section, transfer.drain_payload_bytes);
        let record = named!(section, payload.metadata_record_bytes);
        [
            below(&reserve, &events),
            below(
                &named!(section, queues.progress_records),
                &named!(section, queues.event_records),
            ),
            at_most(&chunk, &request),
            at_most(&chunk, &ordinary),
            at_most(&chunk, &delivery),
            at_most(&record, &reserve),
            at_most(&record, &ordinary),
            at_most(&record, &delivery),
        ]
    }
}

impl Groups {
    /// The limits the relay's section shares.
    pub(super) fn shared(&self) -> Shared {
        Shared {
            resources: self.resources,
            queues: self.queues,
            transfer: self.transfer,
            payload: self.payload.shared(),
            scheduling: self.scheduling.shared(),
            discovery: self.discovery,
            deadlines: self.deadlines.shared(),
        }
    }

    /// What a session's client budget holds beside its terminal model: the
    /// client library's share and the session's held clipboard copy (#476).
    pub(super) fn session_share(&self) -> u64 {
        self.shared()
            .library_share()
            .saturating_add(HELD_COPY_BYTES)
    }
}

impl Limited for Groups {
    const SECTION: &'static str = MONITOR;

    fn ranges(&self) -> Vec<(Named, Range)> {
        let section = MONITOR;
        let Self {
            memory,
            history,
            payload,
            scheduling,
            deadlines,
            retry,
            ui,
            ..
        } = self;
        let before = [
            (named!(section, memory.total_bytes), POSITIVE_64),
            (named!(section, memory.client_bytes), POSITIVE_64),
            (
                named!(section, memory.history_bytes_per_session),
                POSITIVE_64,
            ),
            (named!(section, memory.history_bytes_total), POSITIVE_64),
            (named!(section, memory.queue_bytes_total), POSITIVE_64),
            (named!(section, history.max_rows), HISTORY_ROWS),
        ];
        let after = [
            (named!(section, payload.assembly_records), POSITIVE_32),
            (named!(section, payload.assembly_bytes), POSITIVE_64),
            (named!(section, scheduling.loads), POSITIVE_32),
            (named!(section, scheduling.starts), POSITIVE_32),
            (named!(section, scheduling.newer_start_burst), POSITIVE_32),
            (named!(section, deadlines.load_ms), MILLIS),
            (named!(section, deadlines.shutdown_ms), MILLIS),
            (named!(section, deadlines.final_host_ms), MILLIS),
            (named!(section, deadlines.assembly_ms), MILLIS),
            (named!(section, retry.initial_ms), MILLIS),
            (named!(section, retry.cap_ms), MILLIS),
            (named!(section, retry.jitter_percent), PERCENT),
            (named!(section, retry.admission_ms), MILLIS),
            (named!(section, ui.fps), FPS),
            (named!(section, ui.client_quantum_ms), QUANTUM),
            (named!(section, ui.background_quantum_ms), QUANTUM),
            (named!(section, ui.search_bytes), POSITIVE_64),
        ];
        let shared = self.shared().ranges(section);
        before.into_iter().chain(shared).chain(after).collect()
    }

    /// In this order: the client, history and queue budgets fit the total,
    /// and the client library's whole share fits the client's budget, before
    /// any queue in the share can fall to fit a smaller budget (#970); then
    /// reservations and every other monitor byte budget fit the totals that
    /// include them (each client's queues fit both the aggregate queue
    /// budget and the client's own; the daemon's notification assembly
    /// limits are not monitor budgets); then [`Shared::flow`]; the
    /// per-client quantum fits the aggregate one; the initial retry delay
    /// fits its cap.
    fn rules(&self) -> Vec<Rule> {
        let section = MONITOR;
        let Self {
            memory,
            queues,
            retry,
            ui,
            ..
        } = self;
        let shared = self.shared();
        let total = named!(section, memory.total_bytes);
        let client = named!(section, memory.client_bytes);
        let per_session = named!(section, memory.history_bytes_per_session);
        let history = named!(section, memory.history_bytes_total);
        let queued = named!(section, memory.queue_bytes_total);
        let request = named!(section, queues.request_bytes);
        let events = named!(section, queues.event_bytes);
        let share = Named::sum(
            format!(
                "{} and its {HELD_COPY_BYTES}-byte clipboard copy",
                library_share_name(section)
            ),
            self.session_share(),
            shared.library_causes(section),
        );
        let totals = [
            at_most(&client, &total),
            at_most(&history, &total),
            at_most(&queued, &total),
            at_most(&share, &client),
        ];
        let budgets = [
            at_most(&named!(section, ui.search_bytes), &total),
            at_most(&per_session, &history),
            at_most(&per_session, &client),
            at_most(&request, &queued),
            at_most(&events, &queued),
            at_most(&request, &client),
            at_most(&events, &client),
        ];
        let ordered = [
            at_most(
                &named!(section, ui.client_quantum_ms),
                &named!(section, ui.background_quantum_ms),
            ),
            at_most(
                &named!(section, retry.initial_ms),
                &named!(section, retry.cap_ms),
            ),
        ];
        totals
            .into_iter()
            .chain(shared.within(section, &total))
            .chain(budgets)
            .chain(shared.flow(section))
            .chain(ordered)
            .collect()
    }
}
