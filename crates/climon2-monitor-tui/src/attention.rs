//! The monitor's root OSC 7501 reports to its host
//! (docs/for-humans/protocol/monitor-host): how the terminal interface
//! delivers the monitor library's host attention events, and what of them
//! waits for a host that has yet to take its output.
use climon2_monitor::Event;

use crate::title;

/// Pending attention, monitoring without it, and the root clear on orderly
/// exit.
pub(crate) const BLOCKED: &[u8] =
    b"\x1b]7501;state=blocked:kind=question:app=climon2-monitor\x1b\\";
pub(crate) const WORKING: &[u8] = b"\x1b]7501;state=working:app=climon2-monitor\x1b\\";
pub(crate) const CLEAR: &[u8] = b"\x1b]7501;state=clear\x1b\\";

/// The report that tells the host attention is `pending` or not.
pub(crate) fn report(pending: bool) -> &'static [u8] {
    [WORKING, BLOCKED][usize::from(pending)]
}

/// What the host has yet to hear of attention: the newest state the
/// library reported and the state the host was last handed. The host is
/// handed a state only once it has taken everything handed to it before, as
/// it is handed frames, so however often the state changes meanwhile, one
/// report and one title at most wait for it (#1905).
#[derive(Default)]
pub(crate) struct Reports {
    newest: State,
    handed: State,
}

/// Whether attention is pending, and how many sessions need it: each
/// unknown until the library first reports it.
#[derive(Clone, Copy, Default)]
struct State {
    pending: Option<bool>,
    count: Option<usize>,
}

impl Reports {
    /// Takes `event` when it reports attention or its count (#1504), and
    /// says whether it did. Nothing is written yet.
    pub(crate) fn note(&mut self, event: &Event) -> bool {
        match *event {
            Event::Attention(pending) => self.newest.pending = Some(pending),
            Event::AttentionCount(count) => self.newest.count = Some(count),
            _ => return false,
        }
        true
    }

    /// What to hand the host now: the report of the newest state, then the
    /// title with its count, each only when it differs from what the host
    /// was last handed. The host is taken to have heard it.
    pub(crate) fn hand_on(&mut self) -> Vec<u8> {
        let last = std::mem::replace(&mut self.handed, self.newest);
        let State { pending, count } = self.newest;
        let report = pending.filter(|_| pending != last.pending).map(report);
        let title = count.filter(|_| count != last.count).map(title::set);
        [report.unwrap_or_default(), &title.unwrap_or_default()].concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the host is handed after the library reported `events`.
    fn handed(reports: &mut Reports, events: &[Event]) -> Vec<u8> {
        for event in events {
            reports.note(event);
        }
        reports.hand_on()
    }

    /// NOT-04 (pure supplement, #1504, #1905): the host is handed the
    /// report of pending attention, then the title with its count; no other
    /// event is taken, and nothing is handed until one is.
    #[test]
    fn not_04_the_host_is_handed_the_report_then_the_title() {
        let mut reports = Reports::default();
        assert!(!reports.note(&Event::Bell));
        assert_eq!(reports.hand_on(), b"");
        assert!(reports.note(&Event::AttentionCount(2)));
        assert!(reports.note(&Event::Attention(true)));
        assert_eq!(reports.hand_on(), [BLOCKED, &title::set(2)].concat());
        assert_eq!(reports.hand_on(), b"");
    }

    /// NOT-04 (pure supplement, #1905): of any number of changes between
    /// two hand-ons the host is handed the newest state alone, each part
    /// only when it differs from what it was last handed, and nothing when
    /// the state came back to that.
    #[test]
    fn not_04_only_the_newest_state_is_handed_on_and_only_when_it_changed() {
        use Event::{Attention, AttentionCount};
        let mut reports = Reports::default();
        let none = [Attention(false), AttentionCount(0)];
        assert_eq!(
            handed(&mut reports, &none),
            [WORKING, &title::set(0)].concat()
        );
        let mut flapping = Vec::new();
        for count in 1..=1000 {
            flapping.extend([Attention(true), AttentionCount(count)]);
            flapping.extend(none.clone());
        }
        assert_eq!(handed(&mut reports, &flapping), b"");
        flapping.extend([Attention(true), AttentionCount(3)]);
        let three = [BLOCKED, &title::set(3)].concat();
        assert_eq!(handed(&mut reports, &flapping), three);
        assert_eq!(handed(&mut reports, &[AttentionCount(4)]), title::set(4));
        assert_eq!(
            handed(&mut reports, &none),
            [WORKING, &title::set(0)].concat()
        );
    }

    /// NOT-04 (pure supplement): the host hears each attention state with
    /// the exact bytes.
    #[test]
    fn the_host_hears_each_attention_state_with_its_exact_bytes() {
        let working = b"\x1b]7501;state=working:app=climon2-monitor\x1b\\";
        let blocked = b"\x1b]7501;state=blocked:kind=question:app=climon2-monitor\x1b\\";
        assert_eq!(report(false), &working[..]);
        assert_eq!(report(true), &blocked[..]);
        assert_eq!(CLEAR, b"\x1b]7501;state=clear\x1b\\");
    }
}
