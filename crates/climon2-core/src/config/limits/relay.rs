//! `relay.limits`: the groups the relay shares with the monitor, with its
//! own memory budgets, checked as the monitor's are.
use super::{
    Admission, Deadlines, Discovery, DiscoveryLimits, Memory, Named, POSITIVE_64, Payload, Queues,
    RELAY, Resources, Retry, Scheduling, Shared, Transfer, at_most, first_broken,
    library_share_name, object, out_of_range,
};
use serde::{Deserialize, Serialize};

/// The relay's memory budgets: everything it tracks, and every client's
/// queues together. A relay holds no terminal model and no history, so
/// the monitor's client and history budgets do not exist for it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct RelayMemory {
    total_bytes: u64,
    queue_bytes_total: u64,
}

impl Default for RelayMemory {
    fn default() -> Self {
        Self {
            total_bytes: 268_435_456,
            queue_bytes_total: Memory::default().queue_bytes_total,
        }
    }
}

/// Every group of `relay.limits` as read, before its settings are checked.
/// The monitor's history, retry and UI groups do not exist for the relay.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct RelayGroups {
    #[serde(deserialize_with = "object")]
    memory: RelayMemory,
    #[serde(deserialize_with = "object")]
    resources: Resources,
    #[serde(deserialize_with = "object")]
    queues: Queues,
    #[serde(deserialize_with = "object")]
    transfer: Transfer,
    #[serde(deserialize_with = "object")]
    payload: Payload,
    #[serde(deserialize_with = "object")]
    scheduling: Scheduling,
    #[serde(deserialize_with = "object")]
    discovery: Discovery,
    #[serde(deserialize_with = "object")]
    deadlines: Deadlines,
}

impl RelayGroups {
    fn shared(&self) -> Shared {
        Shared {
            resources: self.resources,
            queues: self.queues,
            transfer: self.transfer,
            payload: self.payload,
            scheduling: self.scheduling,
            discovery: self.discovery,
            deadlines: self.deadlines,
        }
    }

    /// The first rule these limits break: a setting outside its range, in
    /// the order of the groups, or else the first of these, in this order:
    /// the queue total and every other byte budget fit the memory total,
    /// each client's queues fit the queue total, the client library's whole
    /// share fits the memory total, then [`Shared::flow`].
    fn violation(&self) -> Option<String> {
        let section = RELAY;
        let memory = &self.memory;
        let shared = self.shared();
        let total = named!(section, memory.total_bytes);
        let queued = named!(section, memory.queue_bytes_total);
        let ranges = [
            (named!(section, memory.total_bytes), POSITIVE_64),
            (named!(section, memory.queue_bytes_total), POSITIVE_64),
        ];
        let queues = &self.queues;
        let share = Named {
            name: library_share_name(section),
            value: shared.library_share(),
        };
        let budgets = [
            at_most(&named!(section, queues.request_bytes), &queued),
            at_most(&named!(section, queues.event_bytes), &queued),
            at_most(&share, &total),
        ];
        out_of_range(ranges.into_iter().chain(shared.ranges(section))).or_else(|| {
            first_broken(
                [at_most(&queued, &total)]
                    .into_iter()
                    .chain(shared.within(section, &total))
                    .chain(budgets)
                    .chain(shared.flow(section)),
            )
        })
    }
}

/// `relay.limits` (spec #488; resolution #412, items 5 and 6): the
/// monitor's field names, defaults and validation wherever a field
/// applies, with a 268435456-byte memory total, once every setting is
/// within its range and consistent with the others.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "RelayGroups")]
pub struct RelayLimits(RelayGroups);

impl TryFrom<RelayGroups> for RelayLimits {
    type Error = String;

    fn try_from(groups: RelayGroups) -> Result<Self, String> {
        groups.violation().map_or(Ok(Self(groups)), Err)
    }
}

/// The effective values as JSON in the file's own shape, as the relay logs
/// them at its start.
impl std::fmt::Display for RelayLimits {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let json = serde_json::to_string(self).map_err(|_| std::fmt::Error)?;
        formatter.write_str(&json)
    }
}

impl RelayLimits {
    /// The effective `cm1_limits` of every client instance the relay
    /// creates: `client_bytes` is the library's share, as the monitor's
    /// [`Limits::library`] gives it.
    pub fn library(&self) -> crate::native::Limits {
        self.0.shared().library()
    }

    /// `memory.queue_bytes_total`: every client's queues together, which
    /// also bounds what a link connection holds unsent.
    pub fn queue_bytes_total(&self) -> u64 {
        self.0.memory.queue_bytes_total
    }

    /// What the relay's discovery passes read.
    pub fn discovery(&self) -> DiscoveryLimits {
        self.0.shared().discovery()
    }

    /// What admission reserves before each release load and each client's
    /// create, within `memory.total_bytes`. The relay refuses what it
    /// cannot admit and reconsiders nothing, so `admission_ms` keeps the
    /// monitor's default and is never read.
    pub fn admission(&self) -> Admission {
        let shared = self.0.shared();
        shared.admission(self.0.memory.total_bytes, Retry::default().admission_ms)
    }
}
