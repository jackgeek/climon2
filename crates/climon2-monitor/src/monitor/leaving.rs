//! The monitor's shutdown: its one deadline, the supervisor's report and
//! the handover grace (#455).
use super::*;

impl Monitor {
    /// Begins the coordinated shutdown (#118): acquisition, discovery and
    /// retries stop at once, and the supervisor shuts every client down
    /// concurrently, until one deadline that nothing restarts. The relays'
    /// links stay up until the supervisor has reported, so a remote client
    /// leaves through its session stream as a local one does (#503). A
    /// relay forgotten elsewhere since the last look is given up first, as
    /// one this monitor forgot (#1113).
    pub fn shut_down(&mut self) {
        self.forgotten_elsewhere();
        let deadline = self.supervisor.shut_down();
        self.discovery.stop();
        self.leaving = Some(Leaving {
            deadline,
            waiting: Vec::new(),
            report: None,
        });
    }

    /// Whether something a consumer typed or pasted is still to be sent:
    /// keys that wait for a restoration, or the rest of a paste. A step
    /// and its frame send it once the session takes it. A shutdown sends
    /// none of it ([`Monitor::shut_down`] settles only what was sent), so a
    /// consumer that accepted it for someone else steps on until there is
    /// none, for as long as it chooses (#1414).
    pub fn sending(&self) -> bool {
        self.terminals.values().any(Terminal::sending)
    }

    /// One round of a shutdown under way, at `now` on the shutdown's clock
    /// ([`crate::shutdown_now`]): how many sessions it still waits for, or
    /// none once it is over. Its consumer waits a moment its own way, then
    /// says so ([`Monitor::waited`]).
    pub fn waiting(&mut self, now: Instant) -> Option<usize> {
        let discovered = self.discovery.join();
        let leaving = self.leaving.as_mut()?;
        if !waits(leaving.deadline, leaving.report.is_some(), discovered, now) {
            return None;
        }
        if let Some(waiting) = self.supervisor.waiting() {
            leaving.waiting = waiting;
        }
        Some(leaving.waiting.len())
    }

    /// Its consumer waited one round of a shutdown: the supervisor's
    /// report is taken once it is there.
    pub fn waited(&mut self) {
        if let Some(leaving) = self.leaving.as_mut()
            && leaving.report.is_none()
        {
            leaving.report = self.supervisor.report();
            if leaving.report.is_some() {
                self.remote.stop();
            }
        }
    }

    /// What the shutdown proved, discovery's end included, logged: a
    /// monitor that never began one proved nothing of its clients.
    pub fn left(&mut self) -> Verdict {
        self.remote.stop();
        let leaving = self.leaving.take();
        let (waiting, report) = leaving.map_or_else(Default::default, |leaving| {
            (leaving.waiting, leaving.report)
        });
        let mut report = report.unwrap_or_else(|| unfinished(waiting));
        if !self.discovery.join() {
            report.unfinished.push("discovery pass".to_owned());
        }
        report.log();
        report.verdict()
    }
}

/// Whether shutdown, past `deadline` or not, still waits at `now`: for the
/// supervisor's report until the handover grace has passed, and for the
/// discovery pass until a tick has, so a pass that never ends costs no
/// grace when the report came in time.
fn waits(deadline: Instant, reported: bool, discovered: bool, now: Instant) -> bool {
    let until = |grace: Duration| (deadline + grace).checked_duration_since(now).is_some();
    (!reported && until(HANDOVER)) || (!discovered && until(TICK))
}

/// What shutdown knows when the supervisor itself never finished: nothing
/// is confirmed of the sessions it last waited for. Each may have an active
/// connection, for nothing says otherwise, so its missing terminal evidence
/// is named as the supervisor's own report would name it (#1935).
fn unfinished(waiting: Vec<SessionAt>) -> shutdown::Report {
    let evidence = || shutdown::Evidence {
        current: true,
        published: true,
        ..shutdown::Evidence::default()
    };
    shutdown::Report {
        instances: waiting.into_iter().map(|id| (id, evidence())).collect(),
        unfinished: vec!["client supervisor".to_owned()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// EXT-02 (pure supplement, #455): past the shutdown deadline, shutdown
    /// waits the 200 ms handover grace only while the supervisor's report
    /// is missing; a discovery pass that never ends is waited for only a
    /// tick, as before, so with the report in time it costs no grace.
    #[test]
    fn only_a_missing_report_is_waited_for_past_a_tick() {
        let now = climon2_platform::clock::epoch();
        let waits = |deadline, reported, discovered| waits(deadline, reported, discovered, now);
        let ticked = now - std::time::Duration::from_millis(60);
        assert!(waits(ticked, false, true));
        assert!(waits(ticked, false, false));
        assert!(!waits(ticked, true, false));
        assert!(!waits(ticked, true, true));
        let later = now + std::time::Duration::from_secs(60);
        assert!(waits(later, true, false));
        assert!(!waits(later, true, true));
        let graced = now - std::time::Duration::from_secs(1);
        assert!(!waits(graced, false, false));
    }
}
