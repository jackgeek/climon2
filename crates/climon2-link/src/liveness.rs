//! Keepalive and dead-link detection (#477): an established end shows it
//! is alive when it has sent nothing for a while, and declares the link
//! lost when it has heard nothing for longer. Both timings are fixed by
//! link revision 1; there is no setting and no negotiation.

use crate::Time;
use std::time::Duration;

/// How long an established end sends nothing before it sends a keepalive.
const KEEPALIVE_AFTER: Duration = Duration::from_secs(5);
/// How long an established end receives no unit before it declares the
/// link lost.
const SILENCE_MOST: Duration = Duration::from_secs(15);
/// How long an established end sends nothing before its keepalive is late
/// enough to record: a second past its moment, which a caller that steps
/// the end at its deadline never reaches.
const LATE: Duration = Duration::from_secs(6);
/// How long an established end hears nothing before the quiet is worth a
/// record: half the silence that loses the link, and half as long again as
/// a healthy other end ever leaves it.
const QUIET: Duration = Duration::from_millis(7500);

/// A silence of an established link, over now, that was longer than its
/// keepalives allow (#740). Each is told once, whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lapse {
    /// This end had sent nothing for this long when it sent a unit again or
    /// the link ended: its keepalive was late.
    Sent(Duration),
    /// This end had heard nothing for this long when a unit came again or
    /// the link ended.
    Heard(Duration),
}

/// When one end of a link last sent a unit, last received one that
/// decrypted, and last checked its silence.
#[derive(Clone, Copy)]
pub(crate) struct Liveness {
    sent: Time,
    heard: Time,
    checked: Time,
}

impl Liveness {
    pub(crate) fn new() -> Self {
        let start = Time::since_start(Duration::ZERO);
        Self {
            sent: start,
            heard: start,
            checked: start,
        }
    }

    /// This end sent at least one unit at `now`.
    pub(crate) fn sent(&mut self, now: Time) {
        self.sent = now;
    }

    /// At least one unit that decrypted arrived at `now`.
    pub(crate) fn heard(&mut self, now: Time) {
        self.heard = now;
    }

    /// Whether, at `now`, this end has sent nothing for 5 seconds.
    pub(crate) fn keepalive_due(&self, now: Time) -> bool {
        now >= self.sent.after(KEEPALIVE_AFTER)
    }

    /// Whether, at `now`, this end has heard nothing for 15 seconds.
    pub(crate) fn silent(&mut self, now: Time) -> bool {
        self.checked = now;
        now >= self.heard.after(SILENCE_MOST)
    }

    /// How long this end had heard nothing when it last checked its
    /// silence.
    pub(crate) fn quiet(&self) -> Duration {
        self.checked.elapsed().saturating_sub(self.heard.elapsed())
    }

    /// The lapses that a step at `now` ended: it left this end as `after`,
    /// and the link `over` or not.
    pub(crate) fn lapses(self, after: Self, now: Time, over: bool) -> Vec<Lapse> {
        let gap = |before: Time, after: Time, least: Duration| {
            let gap = now.elapsed().saturating_sub(before.elapsed());
            ((over || after != before) && gap >= least).then_some(gap)
        };
        let sent = gap(self.sent, after.sent, LATE).map(Lapse::Sent);
        let heard = gap(self.heard, after.heard, QUIET).map(Lapse::Heard);
        sent.into_iter().chain(heard).collect()
    }

    /// The next moment either timing runs out.
    pub(crate) fn deadline(&self) -> Time {
        let keepalive = self.sent.after(KEEPALIVE_AFTER);
        keepalive.min(self.heard.after(SILENCE_MOST))
    }
}
