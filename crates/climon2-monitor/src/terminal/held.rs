//! Where the control a session terminal holds stands: its authority, the
//! session's geometry and its restoration's phase.
use super::{Authority, Control, TerminalSize};
use climon2_vt::Geometry;

/// Where the held control period's restoration stands. Applied, Ready
/// accepted and painted are distinct.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Phase {
    /// Granted; no restoration has begun yet.
    Granted,
    /// A restoration is staged; the current model, if one was applied in
    /// this period, is the last coherent frame.
    Restoring,
    Applied {
        ready: Readiness,
        painted: bool,
    },
    /// A Display arrived at a geometry the model does not have: it is never
    /// reflowed in place, only replaced by the next restoration.
    Stale,
}

/// Where an applied restoration's Ready stands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Readiness {
    /// Submitted, and not accepted.
    Submitted,
    /// Refused for want of room: it goes again once an answer frees some.
    Waiting,
    Accepted,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Held {
    pub(super) authority: Authority,
    /// The latest effective session geometry.
    pub(super) effective: Geometry,
    pub(super) phase: Phase,
    /// A restoration was applied in this period: the model is live.
    pub(super) live: bool,
    /// The desire last sent in this period, if any.
    pub(super) resized: Option<TerminalSize>,
}

impl Held {
    /// Controlling once the period's restoration is applied and its Ready
    /// accepted, painted or not; Restoring before that.
    pub(super) fn control(self) -> Control {
        match self.phase {
            Phase::Applied {
                ready: Readiness::Accepted,
                ..
            } => Control::Controlling,
            _ => Control::Restoring,
        }
    }

    /// Moves the applied restoration's Ready on, if it stands at `from`:
    /// whether it did.
    pub(super) fn readied(&mut self, from: Readiness, to: Readiness) -> bool {
        let Phase::Applied { ready, .. } = &mut self.phase else {
            return false;
        };
        let stood = *ready == from;
        if stood {
            *ready = to;
        }
        stood
    }
}
