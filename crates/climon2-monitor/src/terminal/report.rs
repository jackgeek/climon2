//! Application focus and viewing as a session terminal reports them.
use super::Authority;

/// A state the monitor reports to the daemon (application focus, viewing),
/// coalesced (owner decision on #114, 2026-11-17): while one report is
/// unanswered no other is submitted, so however often the desire changes
/// the library's operation queue holds at most one of each kind, and the
/// latest desire goes once that answer arrives.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Report {
    /// The value last submitted, with the authority it was submitted under.
    pub(super) sent: Option<(Authority, bool)>,
    /// The one submitted before it: what the daemon still has when the last
    /// one had no effect.
    before: Option<(Authority, bool)>,
    /// The last submitted report is not yet answered.
    pub(super) unanswered: bool,
}

impl Report {
    /// Submits `wanted` when it is `due` and no report is unanswered.
    pub(super) fn submit(&mut self, due: bool, wanted: (Authority, bool)) -> bool {
        let submitted = due && !self.unanswered;
        if submitted {
            *self = Self {
                sent: Some(wanted),
                before: self.sent,
                unanswered: true,
            };
        }
        submitted
    }

    /// The report last submitted had no effect: the daemon has the value it
    /// had before (#1266).
    pub(super) fn unsent(&mut self) {
        self.sent = self.before;
    }
}
