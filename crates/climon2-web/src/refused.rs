//! What the web monitor refused its visitors, counted by reason (spec
//! #1300, Records; D5, M39). A visitor is never listed: whatever it does,
//! it adds one to a number. The numbers leave as one summary a minute
//! ([`Minutes`], and [`crate::records`]), so no visitor decides how much
//! the log or the terminal holds.
use std::time::Duration;

/// Why a visitor was refused, or its connection ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reason {
    /// The request names an address that the web monitor does not serve.
    Address,
    /// The method and path are not on the closed list.
    Path,
    /// The request does not come from the web monitor's own page.
    Origin,
    /// The first line and headers are over their cap.
    Headers,
    /// A body over its cap, or one where none is read.
    Body,
    /// The page that asks is of another build.
    Build,
    /// The request is not what its path expects.
    Request,
    /// What was sent is no HTTP request.
    NotHttp,
    /// An answer to a challenge that signed nobody in.
    NotPaired,
    /// A pairing code was entered while none was outstanding.
    NoPairing,
    /// The connection made room for a newer one.
    Displaced,
    /// The connection reached its time unfinished.
    Deadline,
}

impl Reason {
    /// Every reason, in the order a summary names them.
    pub(crate) const ALL: [Self; 12] = [
        Self::Address,
        Self::Path,
        Self::Origin,
        Self::Headers,
        Self::Body,
        Self::Build,
        Self::Request,
        Self::NotHttp,
        Self::NotPaired,
        Self::NoPairing,
        Self::Displaced,
        Self::Deadline,
    ];

    /// The reason's word in a record.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::Path => "path",
            Self::Origin => "origin",
            Self::Headers => "headers",
            Self::Body => "body",
            Self::Build => "build",
            Self::Request => "request",
            Self::NotHttp => "not_http",
            Self::NotPaired => "not_paired",
            Self::NoPairing => "no_pairing",
            Self::Displaced => "displaced",
            Self::Deadline => "deadline",
        }
    }

    /// The reason as a terminal line says it, after a number.
    pub(crate) fn said(self) -> &'static str {
        match self {
            Self::Address => "at an address not served",
            Self::Path => "not found",
            Self::Origin => "not from the page",
            Self::Headers => "with headers too large",
            Self::Body => "with a body too large or not allowed",
            Self::Build => "from another version's page",
            Self::Request => "malformed",
            Self::NotHttp => "not HTTP",
            Self::NotPaired => "not paired",
            Self::NoPairing => "pairing with no code outstanding",
            Self::Displaced => "displaced by newer connections",
            Self::Deadline => "unfinished after 10 seconds",
        }
    }

    /// Whether one refusal for this reason has a record of its own at
    /// the most detailed level. A failed credential check has none at any
    /// level (D7): it is only counted.
    pub(crate) fn listed(self) -> bool {
        self != Self::NotPaired
    }
}

/// How many visitors were refused for each reason since the numbers were
/// last taken.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Counts([u64; Reason::ALL.len()]);

impl Counts {
    /// One more for `reason`. A number that is full stays full.
    pub(crate) fn count(&mut self, reason: Reason) {
        let counted = &mut self.0[reason as usize];
        *counted = counted.saturating_add(1);
    }

    /// How many for `reason`.
    pub(crate) fn of(&self, reason: Reason) -> u64 {
        self.0[reason as usize]
    }

    /// How many in all.
    pub(crate) fn total(&self) -> u64 {
        let counts = self.0.iter();
        counts.fold(0, |total, counted| total.saturating_add(*counted))
    }

    /// The numbers so far, when there are any, and none are left here.
    pub(crate) fn take(&mut self) -> Option<Self> {
        let taken = std::mem::take(self);
        (taken != Self::default()).then_some(taken)
    }

    /// The numbers as a terminal line says them: the reasons that have
    /// any, in their order.
    pub(crate) fn said(&self) -> String {
        let reasons = Reason::ALL.iter();
        let counted = reasons.filter(|reason| self.of(**reason) != 0);
        let said: Vec<String> = counted
            .map(|reason| format!("{} {}", self.of(*reason), reason.said()))
            .collect();
        said.join(", ")
    }
}

/// How often a summary of the visitors comes at most.
pub(crate) const EVERY: Duration = Duration::from_secs(60);

/// When the next summary of the visitors is due: at each whole minute
/// that the web monitor has run.
#[derive(Debug)]
pub(crate) struct Minutes {
    /// The monotonic reading at the start.
    started: Duration,
    /// How long after the start the next summary is due.
    next: Duration,
}

impl Minutes {
    /// The minutes of a web monitor that started at the monotonic reading
    /// `started`.
    pub(crate) fn since(started: Duration) -> Self {
        Self {
            started,
            next: EVERY,
        }
    }

    /// Whether a summary is due at the monotonic reading `now`: once for
    /// each whole minute run, and once for a clock that leapt past
    /// several. The next is due at the next whole minute.
    pub(crate) fn due(&mut self, now: Duration) -> bool {
        let running = now.saturating_sub(self.started);
        if running < self.next {
            return false;
        }
        let minutes = running.as_secs() / EVERY.as_secs();
        self.next = Duration::from_secs((minutes + 1).saturating_mul(EVERY.as_secs()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MILLI: Duration = Duration::from_millis(1);
    const STARTED: Duration = Duration::from_secs(5);

    /// Each reason has a number of its own, and the total is their sum.
    #[test]
    fn each_reason_is_counted_by_itself() {
        let mut counts = Counts::default();
        assert_eq!(counts.total(), 0);
        for (times, reason) in Reason::ALL.into_iter().enumerate() {
            for _ in 0..=times {
                counts.count(reason);
            }
        }
        for (times, reason) in Reason::ALL.into_iter().enumerate() {
            assert_eq!(counts.of(reason), times as u64 + 1, "{reason:?}");
        }
        assert_eq!(counts.total(), 78);
    }

    /// A number that is full stays full, and so does the total.
    #[test]
    fn a_full_number_stays_full() {
        let mut counts = Counts::default();
        counts.0[Reason::Path as usize] = u64::MAX - 1;
        counts.count(Reason::Path);
        assert_eq!(counts.of(Reason::Path), u64::MAX);
        counts.count(Reason::Path);
        assert_eq!(counts.of(Reason::Path), u64::MAX);
        counts.count(Reason::Origin);
        assert_eq!(counts.total(), u64::MAX);
    }

    /// Taking the numbers leaves none; with none there is nothing to
    /// take.
    #[test]
    fn the_numbers_are_taken_once() {
        let mut counts = Counts::default();
        assert_eq!(counts.take(), None);
        counts.count(Reason::Deadline);
        let taken = counts.take().expect("one was counted");
        assert_eq!(taken.of(Reason::Deadline), 1);
        assert_eq!(taken.total(), 1);
        assert_eq!(counts.take(), None);
    }

    /// The words of the records are fixed, and no two reasons share one.
    #[test]
    fn each_reason_has_its_own_words() {
        let words = Reason::ALL.map(Reason::word);
        assert_eq!(
            words,
            [
                "address",
                "path",
                "origin",
                "headers",
                "body",
                "build",
                "request",
                "not_http",
                "not_paired",
                "no_pairing",
                "displaced",
                "deadline"
            ]
        );
        let mut said = Reason::ALL.map(Reason::said).to_vec();
        said.sort_unstable();
        said.dedup();
        assert_eq!(said.len(), Reason::ALL.len());
    }

    /// D7: every reason but a failed credential check has single records.
    #[test]
    fn only_a_failed_credential_check_is_never_listed() {
        let unlisted: Vec<Reason> = Reason::ALL
            .into_iter()
            .filter(|reason| !reason.listed())
            .collect();
        assert_eq!(unlisted, [Reason::NotPaired]);
    }

    /// A line names the reasons that have any, in their order.
    #[test]
    fn a_line_names_only_the_reasons_that_have_any() {
        let mut counts = Counts::default();
        assert_eq!(counts.said(), "");
        counts.count(Reason::Deadline);
        counts.count(Reason::Path);
        counts.count(Reason::Path);
        assert_eq!(counts.said(), "2 not found, 1 unfinished after 10 seconds");
        let mut all = Counts::default();
        Reason::ALL.into_iter().for_each(|reason| all.count(reason));
        assert_eq!(
            all.said(),
            "1 at an address not served, 1 not found, 1 not from the page, \
             1 with headers too large, 1 with a body too large or not allowed, \
             1 from another version's page, 1 malformed, 1 not HTTP, 1 not paired, \
             1 pairing with no code outstanding, 1 displaced by newer connections, \
             1 unfinished after 10 seconds"
        );
    }

    /// A summary is due at each whole minute run and not a millisecond
    /// before, once.
    #[test]
    fn a_summary_is_due_every_minute_and_not_before() {
        let mut minutes = Minutes::since(STARTED);
        assert!(!minutes.due(STARTED));
        assert!(!minutes.due(STARTED + EVERY - MILLI));
        assert!(minutes.due(STARTED + EVERY));
        assert!(!minutes.due(STARTED + EVERY), "once");
        assert!(!minutes.due(STARTED + 2 * EVERY - MILLI));
        assert!(minutes.due(STARTED + 2 * EVERY + MILLI));
        assert!(!minutes.due(STARTED + 3 * EVERY - MILLI));
        assert!(minutes.due(STARTED + 3 * EVERY));
    }

    /// A clock that leaps past several minutes makes one summary due, and
    /// the next at the next whole minute. A reading before the start,
    /// which no monotonic clock gives, is no time run.
    #[test]
    fn a_leap_past_several_minutes_is_due_once() {
        let mut minutes = Minutes::since(STARTED);
        assert!(!minutes.due(Duration::ZERO));
        assert!(minutes.due(STARTED + 5 * EVERY + MILLI));
        assert!(!minutes.due(STARTED + 6 * EVERY - MILLI));
        assert!(minutes.due(STARTED + 6 * EVERY));
    }
}
