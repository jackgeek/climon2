//! The toast on screen: how it begins, goes back to the queue, starts its
//! hold and ends.
use super::*;

/// A toast waiting to show, and whether its bell already rang: one handed
/// back by its consumer's layout never rings twice.
pub(super) struct Queued {
    pub(super) toast: Toast,
    pub(super) rang: bool,
}

impl Queued {
    /// `toast`, newly queued: its bell has not rung.
    pub(super) fn new(toast: Toast) -> Self {
        Self { toast, rang: false }
    }
}

/// The toast on screen.
pub(super) struct Shown {
    pub(super) content: Toast,
    pub(super) rang: bool,
    pub(super) began: Instant,
    /// How long after it began the frame showing its full title finished
    /// writing to the host: its hold starts then.
    pub(super) titled: Option<Duration>,
    /// How long after it began it was dismissed.
    pub(super) dismissed: Option<Duration>,
}

impl Toasts {
    /// Advances to `now`: a toast that has disappeared goes, and the next
    /// one begins drawing if none shows and its consumer says it `fits`.
    pub fn advance(&mut self, now: Instant, fits: impl Fn(&Toast) -> bool) {
        let timings = self.timings;
        self.shown = self.shown.take().filter(|shown| !shown.ended(now, timings));
        if self.shown.is_some() {
            return;
        }
        let next = self.waiting.front().map(|queued| &queued.toast);
        let more = more();
        let next = next.or_else(|| self.more.then_some(&more));
        if !next.is_some_and(fits) {
            return;
        }
        let Queued { toast, rang } = self.waiting.pop_front().unwrap_or_else(|| {
            self.more = false;
            Queued::new(more)
        });
        self.shown = Some(Shown {
            content: toast,
            rang,
            began: now,
            titled: None,
            dismissed: None,
        });
    }

    /// Its consumer's layout no longer has room for the shown toast at
    /// `now` (TST-04): erased at once, it goes back to the front of the
    /// queue to show again in full later, never ringing twice. One already
    /// disappearing, dismissed or fading, just goes.
    pub fn requeue(&mut self, now: Instant) {
        let Some(shown) = self.shown.take() else {
            return;
        };
        let schedule = shown.schedule(self.timings);
        if shown.dismissed.is_none() && shown.elapsed(now) < schedule.fade {
            self.waiting.push_front(Queued {
                toast: shown.content,
                rang: shown.rang,
            });
        }
    }

    /// The shown toast, by when it began, while the frame drawn at `now`
    /// shows its full title for the first time, which only a frame it is
    /// `placed` in can: once that frame has been written to the host, the
    /// hold starts and any bell rings ([`Toasts::titled`]).
    pub fn titling(&self, now: Instant, placed: bool) -> Option<Instant> {
        let shown = self.shown.as_ref().filter(|_| placed);
        let titling = shown
            .filter(|shown| shown.titled.is_none() && shown.text(now, self.timings) == Text::Shown);
        titling.map(|shown| shown.began)
    }

    /// A frame showing the full title of the toast that began at `toast`
    /// finished writing to the host at `at`: its hold starts then, once,
    /// unless it was dismissed first. Whether its bell rings: only for an
    /// attention or final outcome toast whose bell has not rung before.
    /// The monitor's log records each time a toast's title is shown, by its
    /// kind and the session it is about, never by its text (#1173): a toast
    /// is on screen for under three seconds, its record lasts.
    pub fn titled(&mut self, toast: Instant, at: Instant) -> bool {
        let shown = self.shown.as_mut().filter(|shown| shown.began == toast);
        let Some(shown) = shown.filter(|shown| shown.titled.is_none() && shown.dismissed.is_none())
        else {
            return false;
        };
        shown.titled = Some(at.saturating_duration_since(shown.began));
        let content = &shown.content;
        let session = content.session.as_ref().map(tracing::field::display);
        tracing::info!(kind = ?content.kind, session, "toast shown");
        let rings = shown.content.kind.rings() && !shown.rang;
        shown.rang |= rings;
        rings
    }

    /// Dismisses the shown toast at `now`: its text fades, or, before its
    /// title has been shown, what was drawn is erased at once.
    pub fn dismiss(&mut self, now: Instant) {
        if let Some(shown) = &mut self.shown {
            let at = now.saturating_duration_since(shown.began);
            shown.dismissed.get_or_insert(at);
        }
    }
}

impl Shown {
    pub(super) fn elapsed(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.began)
    }

    pub(super) fn schedule(&self, timings: Timings) -> Schedule {
        schedule(timings, self.titled, self.dismissed)
    }

    pub(super) fn ended(&self, now: Instant, timings: Timings) -> bool {
        self.elapsed(now) >= self.schedule(timings).end
    }

    /// How its text shows at `now`.
    pub(super) fn text(&self, now: Instant, timings: Timings) -> Text {
        text(self.elapsed(now), &self.schedule(timings))
    }
}
