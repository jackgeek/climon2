//! The toast on screen: how it begins, goes back to the queue, starts its
//! hold and ends.
use super::*;

/// A toast waiting to show.
pub(super) struct Queued {
    pub(super) toast: Toast,
    /// The views in which its bell rings no more (`bells`): one handed back
    /// by its consumer's layout never rings twice.
    pub(super) rang: Views,
    /// The views it is for: one at least.
    pub(super) views: Views,
    /// How long it holds, for a tip alone: every other toast holds as the
    /// timings say.
    pub(super) tip: Option<Duration>,
}

impl Queued {
    /// `toast`, newly queued for `views`: its bell has not rung.
    pub(super) fn new(toast: Toast, views: Views) -> Self {
        Self {
            toast,
            rang: Views::new(),
            views,
            tip: None,
        }
    }

    /// It begins at `now`, `roomless` having no room for it.
    fn begin(self, now: Instant, roomless: Views) -> Shown {
        Shown {
            content: self.toast,
            rang: self.rang,
            views: self.views,
            tip: self.tip,
            seen: Views::new(),
            roomless,
            began: now,
            titled: None,
            dismissed: None,
        }
    }
}

/// The toast on screen.
pub(super) struct Shown {
    pub(super) content: Toast,
    /// The views in which its bell rings no more (`bells`).
    pub(super) rang: Views,
    /// The views it is for: one at least.
    pub(super) views: Views,
    /// How long it holds, for a tip alone.
    pub(super) tip: Option<Duration>,
    /// Those that showed its full title.
    pub(super) seen: Views,
    /// Those with no room for it, as they last said.
    pub(super) roomless: Views,
    pub(super) began: Instant,
    /// How long after it began the frame showing its full title finished
    /// writing to the host: its hold starts then.
    pub(super) titled: Option<Duration>,
    /// How long after it began it was dismissed.
    pub(super) dismissed: Option<Duration>,
}

impl Toasts {
    /// Advances to `now`: a toast that has disappeared goes, and the next
    /// one begins drawing if none shows, or only a tip does, and its
    /// consumer says it `fits`. For a consumer with one view.
    pub fn advance(&mut self, now: Instant, fits: impl Fn(&Toast) -> bool) {
        self.advance_in(now, |_, toast| fits(toast));
    }

    /// [`Toasts::advance`] where each view says whether a toast `fits` in
    /// it. An announcement some view has room for interrupts any other
    /// toast, which shows again in full later.
    pub(crate) fn advance_in(&mut self, now: Instant, fits: impl Fn(HolderId, &Toast) -> bool) {
        self.settle(now);
        let announced = views::first(self.announcements.iter().map(Queued::meant), &fits);
        if announced.is_some() {
            self.give_way(now);
        }
        if self.shown.as_ref().is_some_and(|shown| shown.stays(now)) {
            return;
        }
        let next = match announced {
            Some(at) => self.announcements.remove(at),
            None => self.next(&fits),
        };
        let next = next.or_else(|| self.tipped(&fits)).map(|next| {
            let without = |view: &HolderId| !fits(*view, &next.toast);
            let roomless = next.views.iter().copied().filter(without).collect();
            next.begin(now, roomless)
        });
        // A tip on screen stays while nothing takes its place.
        self.shown = next.or_else(|| self.shown.take());
    }

    /// The waiting tip, taken, if no toast shows or waits and some view has
    /// room for it.
    fn tipped(&mut self, fits: &impl Fn(HolderId, &Toast) -> bool) -> Option<Queued> {
        let queued = self.waiting.len() + self.announcements.len();
        let idle = self.shown.is_none() && queued == 0 && !self.more;
        self.tip
            .take_if(|tip| idle && tip.views.iter().any(|view| fits(*view, &tip.toast)))
    }

    /// A toast that has disappeared goes, and one no view has room for any
    /// more goes back to the queue.
    fn settle(&mut self, now: Instant) {
        let timings = self.timings;
        if let Some(shown) = self.shown.take_if(|shown| shown.ended(now, timings)) {
            self.over(shown);
        }
        if self.shown.as_ref().is_some_and(Shown::homeless) {
            self.requeue(now);
        }
    }

    /// The shown toast gives way to an announcement, unless it is one, or
    /// began at this very `now`: when it began tells a toast from the next.
    /// A tip gives way as it does to any toast, for good.
    fn give_way(&mut self, now: Instant) {
        let ordinary =
            |shown: &Shown| shown.tip.is_none() && shown.content.kind != Kind::Announcement;
        if (self.shown.as_ref()).is_some_and(|shown| ordinary(shown) && shown.began < now) {
            self.requeue(now);
        }
    }

    /// Takes the next toast some view has room for, or else the [`MORE`]
    /// toast that follows them.
    fn next(&mut self, fits: &impl Fn(HolderId, &Toast) -> bool) -> Option<Queued> {
        let more = more();
        let last = self.more.then_some((&more, &self.left_out));
        let at = views::first(self.waiting.iter().map(Queued::meant).chain(last), fits)?;
        self.waiting.remove(at).or_else(|| {
            self.more = false;
            Some(Queued::new(more, std::mem::take(&mut self.left_out)))
        })
    }

    /// Its consumer's layout no longer has room for the shown toast at
    /// `now` (TST-04): erased at once, it goes back to the front of the
    /// queue to show again in full later, never ringing twice; a tip waits as
    /// it did before it showed. One already disappearing, dismissed or
    /// fading, just goes.
    pub fn requeue(&mut self, now: Instant) {
        let Some(shown) = self.shown.take() else {
            return;
        };
        let schedule = shown.schedule(self.timings);
        if shown.dismissed.is_none() && shown.elapsed(now) < schedule.fade {
            self.put_back(shown);
        } else {
            self.over(shown);
        }
    }

    /// `shown` waits again, before the others of its queue, or as the tip.
    fn put_back(&mut self, shown: Shown) {
        let back = Queued {
            toast: shown.content,
            rang: shown.rang,
            views: shown.views,
            tip: shown.tip,
        };
        match (back.tip, back.toast.kind) {
            (Some(_), _) => self.tip = Some(back),
            (None, Kind::Announcement) => self.announcements.push_front(back),
            (None, _) => self.waiting.push_front(back),
        }
    }

    /// `shown` is over, but for an announcement in the views that have yet
    /// to show it.
    fn over(&mut self, mut shown: Shown) {
        shown.views = &shown.views - &shown.seen;
        if shown.content.kind == Kind::Announcement && !shown.views.is_empty() {
            self.put_back(shown);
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
        self.titled_in(HolderId::SOLE, toast, at)
    }

    /// [`Toasts::titled`] in `view`: the first view to show the full title
    /// of a toast starts its hold in all of them, and its bell rings in each
    /// that has room for it (`bells`). Whether it rings in `view`.
    pub(crate) fn titled_in(&mut self, view: HolderId, toast: Instant, at: Instant) -> bool {
        let shown = self.shown.as_mut();
        let Some(shown) = shown.filter(|shown| shown.began == toast && shown.meant_for(view))
        else {
            return false;
        };
        shown.seen.insert(view);
        shown.roomless.remove(&view);
        if shown.titled.is_some() || shown.dismissed.is_some() {
            return false;
        }
        shown.titled = Some(at.saturating_duration_since(shown.began));
        let content = &shown.content;
        let session = content.session.as_ref().map(tracing::field::display);
        tracing::info!(kind = ?content.kind, session, "toast shown");
        let ringing = shown.first_shown();
        let rings = ringing.contains(&view);
        self.bells.extend(ringing);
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
    /// Whether it stays when another toast can show at `now`: all but a tip
    /// do, and one that began at this very `now`, as when it began tells a
    /// toast from the next.
    fn stays(&self, now: Instant) -> bool {
        self.tip.is_none() || self.began >= now
    }

    /// Whether it is for `view`.
    pub(super) fn meant_for(&self, view: HolderId) -> bool {
        self.views.contains(&view)
    }

    /// Whether no view it is for has room for it.
    pub(super) fn homeless(&self) -> bool {
        self.views.is_subset(&self.roomless)
    }

    pub(super) fn elapsed(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.began)
    }

    /// `timings`, with a tip's own hold.
    pub(super) fn timings(&self, timings: Timings) -> Timings {
        let hold = self.tip.unwrap_or(timings.hold);
        Timings { hold, ..timings }
    }

    pub(super) fn schedule(&self, timings: Timings) -> Schedule {
        schedule(self.timings(timings), self.titled, self.dismissed)
    }

    pub(super) fn ended(&self, now: Instant, timings: Timings) -> bool {
        self.elapsed(now) >= self.schedule(timings).end
    }

    /// How its text shows at `now`.
    pub(super) fn text(&self, now: Instant, timings: Timings) -> Text {
        text(self.elapsed(now), &self.schedule(timings))
    }
}
