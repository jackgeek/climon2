//! How a relay's link connection ended, as its thread logs it: a failed
//! dial, a refusal, a link left for the store, and an established link's
//! end with its counters (R14, R15).
use super::{Linked, Linking, Wire, abandoned};
use crate::redial::{self, Ending};
use climon2_core::pairing::Relay;
use climon2_link::{Ended, HubClose, HubEnd, Link, Opening, Revisions};
use std::time::Duration;

use super::super::withdrawn::Withdrawn;

/// The log's target for these records: the link thread's, as before
/// they moved here.
const HOLD: &str = "climon2_monitor::remote::hold";

impl Linking {
    /// A dial of `relay` failed with `error`: the first since it last
    /// linked is logged at INFO, the rest at DEBUG only (R14).
    pub(super) fn dial_failed(&self, relay: &Relay, error: &str) {
        let dials = self.dials.get();
        if self.failed.replace(true) {
            tracing::debug!(target: HOLD, relay = relay.name, error, dials, "relay dial failed");
        } else {
            tracing::info!(target: HOLD, relay = relay.name, error, "relay dial failed");
        }
    }

    /// The connection to `relay` was left because the store `withdrawn`
    /// it, with no Close: an established link's end is logged with its
    /// counters, carried over `wire`, and a dial is logged as abandoned.
    pub(super) fn left(
        &self,
        relay: &Relay,
        linked: Option<Linked>,
        wire: &Wire,
        withdrawn: Withdrawn,
    ) {
        let Some(linked) = linked else {
            return abandoned(relay, withdrawn);
        };
        self.refused.set(None);
        self.relayed.lost(linked.connection);
        let why = withdrawn.why();
        tracing::info!(target: HOLD, relay = relay.name, why, "relay link ended");
        self.counted(relay, linked, wire, 0);
    }

    /// The link connection to `relay` that `end` held is over, linked
    /// as `linked` says: how it ended, and how long it was linked.
    /// One that never linked and was not refused is a failed dial. One
    /// that linked leaves a line of counters, carried over `wire`, and
    /// one that was lost a line saying why, as `cause` gives it.
    pub(super) fn ended(
        &self,
        relay: &Relay,
        end: &HubEnd,
        linked: Option<Linked>,
        wire: &Wire,
        cause: &str,
    ) -> (Ending, Duration) {
        let ending = redial::ended(end.opening(), end.link());
        let Some(linked) = linked else {
            self.unlinked(relay, ending, end.opening());
            return (ending, Duration::ZERO);
        };
        self.refused.set(None);
        self.relayed.lost(linked.connection);
        tracing::info!(target: HOLD, relay = relay.name, why = ending.why, "relay link ended");
        super::super::counted::lost(&relay.name, end.link(), cause);
        let broke = u64::from(*end.link() == Link::Ended(Ended::Left(HubClose::ProtocolViolation)));
        (ending, self.counted(relay, linked, wire, broke))
    }

    /// Logs the line of counters of the link to `relay` that `linked`
    /// was, carried over `wire`, having itself broken the protocol
    /// `broke` times (R15): how long it was linked.
    pub(super) fn counted(
        &self,
        relay: &Relay,
        linked: Linked,
        wire: &Wire,
        broke: u64,
    ) -> Duration {
        let up = self.clock.now().saturating_duration_since(linked.at);
        let counters = linked.counters;
        tracing::info!(target: HOLD,
            relay = relay.name,
            up_seconds = up.as_secs(),
            streams_opened = counters.opened,
            streams_refused_for_resources = counters.refused_for_resources,
            streams_fell_behind = counters.fell_behind,
            bytes_to_relay = wire.sent,
            bytes_from_relay = wire.received,
            violations = counters.violations + broke,
            "relay link counters"
        );
        up
    }

    /// A connection to `relay` that never linked ended as `ending`, its
    /// opening exchange as `opening`: a failed dial, unless the relay
    /// refused it.
    pub(super) fn unlinked(&self, relay: &Relay, ending: Ending, opening: &Opening) {
        if ending == redial::LOST {
            return self.dial_failed(relay, "the link was not established");
        }
        self.refusal(relay, ending.why, opening);
    }

    /// A link that never linked ended for `why`, its opening exchange
    /// ending as `opening`: logged when the reason changes, so a relay
    /// refusing every minute logs once. An incompatible relay's
    /// refusal names both link revision lists and the machine to
    /// upgrade (V15).
    pub(super) fn refusal(&self, relay: &Relay, why: &'static str, opening: &Opening) {
        if self.refused.replace(Some(why)) == Some(why) {
            return;
        }
        match opening {
            Opening::Incompatible { theirs } => {
                let detail = crate::links::incompatible(&Revisions::published(), theirs);
                tracing::warn!(target: HOLD, relay = relay.name, why, "relay link refused: {detail}");
            }
            _ => tracing::info!(target: HOLD, relay = relay.name, why, "relay link refused"),
        }
    }
}
