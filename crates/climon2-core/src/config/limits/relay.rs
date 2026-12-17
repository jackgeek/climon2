//! `relay.limits`: the limits the relay shares with the monitor, with its
//! own memory budgets, checked as the monitor's are.
use super::{
    Admission, Discovery, DiscoveryLimits, Fitted, Fitting, Limited, Memory, Named, POSITIVE_64,
    Queues, RELAY, Range, Read, Resources, Retry, Rule, Shared, SharedDeadlines, SharedPayload,
    SharedScheduling, Transfer, at_most, fit, table,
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
/// What only the monitor has (its history, retry and UI groups, and its own
/// settings of the groups below) does not exist for the relay.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct RelayGroups {
    #[serde(deserialize_with = "table")]
    memory: RelayMemory,
    #[serde(deserialize_with = "table")]
    resources: Resources,
    #[serde(deserialize_with = "table")]
    queues: Queues,
    #[serde(deserialize_with = "table")]
    transfer: Transfer,
    #[serde(deserialize_with = "table")]
    payload: SharedPayload,
    #[serde(deserialize_with = "table")]
    scheduling: SharedScheduling,
    #[serde(deserialize_with = "table")]
    discovery: Discovery,
    #[serde(deserialize_with = "table")]
    deadlines: SharedDeadlines,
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
}

impl Limited for RelayGroups {
    const SECTION: &'static str = RELAY;

    fn ranges(&self) -> Vec<(Named, Range)> {
        let section = RELAY;
        let memory = &self.memory;
        [
            (named!(section, memory.total_bytes), POSITIVE_64),
            (named!(section, memory.queue_bytes_total), POSITIVE_64),
        ]
        .into_iter()
        .chain(self.shared().ranges(section))
        .collect()
    }

    /// In this order: the queue total fits the memory total, and so does the
    /// client library's whole share, before any queue in the share can fall
    /// to fit a smaller budget (#970); every other byte budget fits the
    /// memory total, each client's queues fit the queue total, then
    /// [`Shared::flow`].
    fn rules(&self) -> Vec<Rule> {
        let section = RELAY;
        let memory = &self.memory;
        let shared = self.shared();
        let total = named!(section, memory.total_bytes);
        let queued = named!(section, memory.queue_bytes_total);
        let queues = &self.queues;
        let share = Named::sum(
            super::library_share_name(section),
            shared.library_share(),
            shared.library_causes(section),
        );
        let budgets = [
            at_most(&named!(section, queues.request_bytes), &queued),
            at_most(&named!(section, queues.event_bytes), &queued),
        ];
        [at_most(&queued, &total), at_most(&share, &total)]
            .into_iter()
            .chain(shared.within(section, &total))
            .chain(budgets)
            .chain(shared.flow(section))
            .collect()
    }
}

/// `relay.limits` (spec #488; resolution #412, items 5 and 6): the
/// monitor's field names, defaults and validation wherever a field
/// applies, with a 268435456-byte memory total, once every setting is
/// within its range and every limit the file leaves unset has given way to
/// the limits it sets (#970); and how they gave way.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(try_from = "Read<RelayGroups>")]
pub struct RelayLimits(RelayGroups, Fitting);

impl TryFrom<Read<RelayGroups>> for RelayLimits {
    type Error = String;

    fn try_from(read: Read<RelayGroups>) -> Result<Self, String> {
        fit::fitted(read).map(|(groups, fitting)| Self(groups, fitting))
    }
}

/// The effective values, in the file's own shape.
impl Serialize for RelayLimits {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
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

    /// Each limit the file leaves unset that gave way to a setting it sets
    /// (#970), with its value in use and the setting it fits, in the order
    /// of the groups.
    pub fn fitted(&self) -> Vec<Fitted> {
        fit::moves(&self.0, &self.1)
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
