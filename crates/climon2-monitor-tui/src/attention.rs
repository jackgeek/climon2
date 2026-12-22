//! The monitor's root OSC 7501 reports to its host
//! (docs/for-humans/protocol/monitor-host): how the terminal interface
//! delivers the monitor library's host attention events.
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

/// What the host is told of `event`: whether attention is pending, or the
/// title that counts it (#1504). Any other event tells it nothing here.
pub(crate) fn told(event: &Event) -> Option<Vec<u8>> {
    match *event {
        Event::Attention(pending) => Some(report(pending).to_vec()),
        Event::AttentionCount(count) => Some(title::set(count)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NOT-04 (pure supplement, #1504): the host is told of pending
    /// attention by its report and of the count by its title, and of no
    /// other event.
    #[test]
    fn not_04_the_host_is_told_of_attention_and_its_count_alone() {
        assert_eq!(told(&Event::Attention(true)), Some(BLOCKED.to_vec()));
        assert_eq!(told(&Event::AttentionCount(2)), Some(title::set(2)));
        assert_eq!(told(&Event::Bell), None);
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
