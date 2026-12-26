//! One toast queue for several views (spec #1300, "Toasts across web
//! views"; #1137, "Toasts and the bell"; #1319). A view is a holder of the
//! monitor's, whether or not it has selected a session. A toast is for the
//! views there were when it was raised, so one that comes, or comes back,
//! later is never shown an old one:
//!
//! - what a session announces, for every view but one that viewed the
//!   session as it did. Holding or reading a session is not viewing it;
//! - a session's clipboard copy, for every view;
//! - a notice, for the view that raised it;
//! - a link toast and a tip, for every view;
//! - an announcement, for the views its consumer names.
//!
//! One toast shows at a time, in every view it is for that has room. It
//! goes from all of them at once: when it has been held since the first of
//! them showed it in full, or when any of them dismisses it. A view with no
//! room for its next toast, or none for it, waits, and holds up no other.
use super::*;

/// The views a toast is for.
pub(super) type Views = BTreeSet<HolderId>;

/// A toast and the views it is for.
type Meant<'a> = (&'a Toast, &'a Views);

/// Where in `queue` the next toast to show is: the first one that is the
/// first of a view it `fits` in. No view is shown a toast ahead of one it
/// has yet to have room for, unless another view is.
pub(super) fn first<'a>(
    mut queue: impl Iterator<Item = Meant<'a>>,
    fits: &impl Fn(HolderId, &Toast) -> bool,
) -> Option<usize> {
    let mut waiting = Views::new();
    queue.position(|(toast, views)| {
        let shows = views.difference(&waiting).any(|view| fits(*view, toast));
        waiting.extend(views);
        shows
    })
}

impl Queued {
    pub(super) fn meant(&self) -> Meant<'_> {
        (&self.toast, &self.views)
    }
}

/// The views there are.
impl Toasts {
    /// `view` is there from now on: the toasts raised before are not for
    /// it.
    pub(crate) fn join(&mut self, view: HolderId) {
        self.views.insert(view);
    }

    /// `view` is gone, and what only it was to show goes with it.
    pub(crate) fn part(&mut self, view: HolderId) {
        self.views.remove(&view);
        self.bells.remove(&view);
        let mut left = |queued: &mut Queued| {
            queued.views.remove(&view);
            !queued.views.is_empty()
        };
        self.announcements.retain_mut(&mut left);
        self.waiting.retain_mut(&mut left);
        self.tip.take_if(|tip| !left(tip));
        self.left_out.remove(&view);
        self.more &= !self.left_out.is_empty();
        self.shown.take_if(|shown| {
            shown.views.remove(&view);
            shown.views.is_empty()
        });
    }

    /// Every view but `viewer`.
    pub(super) fn all_but(&self, viewer: Option<HolderId>) -> Views {
        let others = self.views.iter().filter(|view| Some(**view) != viewer);
        others.copied().collect()
    }
}

/// What is queued, and for whom.
impl Toasts {
    /// `toast` queues for `views` behind at most two others, the shown one
    /// included, so however frames batch arrivals the same toasts show;
    /// past them, and until it shows, the [`MORE`] toast stands for every
    /// later one. One view that has as many waiting keeps no toast from
    /// the others. An announcement never makes way for that toast.
    pub(super) fn queue_for(&mut self, toast: Toast, views: Views) {
        if views.is_empty() {
            return;
        }
        if toast.kind == Kind::Announcement {
            self.announcements.push_back(Queued::new(toast, views));
        } else if views.iter().all(|view| self.full(*view)) {
            self.more = true;
            self.left_out.extend(views);
        } else {
            self.waiting.push_back(Queued::new(toast, views));
        }
    }

    /// Whether the queue is full for `view`: an announcement and a tip take
    /// no place in it.
    fn full(&self, view: HolderId) -> bool {
        let shown = self.shown.iter().filter(|shown| shown.meant_for(view));
        let shown =
            shown.filter(|shown| shown.tip.is_none() && shown.content.kind != Kind::Announcement);
        let waiting = self.waiting.iter();
        let waiting = waiting.filter(|queued| queued.views.contains(&view));
        self.left_out.contains(&view) || shown.count() + waiting.count() >= QUEUED
    }

    /// A notice, `toast`, queues for `views` unless each of them has one
    /// the same queued or shown.
    pub(super) fn merge(&mut self, toast: Toast, views: Views) {
        let shown = self
            .shown
            .iter()
            .map(|shown| (&shown.content, &shown.views));
        let mut queued = shown.chain(self.waiting.iter().map(Queued::meant));
        if !queued.any(|(other, meant)| *other == toast && views.is_subset(meant)) {
            self.queue_for(toast, views);
        }
    }

    /// [`Toasts::notice`] for `view` alone, which it is about.
    pub(crate) fn notice_in(&mut self, view: HolderId, kind: Kind, text: String) {
        let views = self.among(&[view]);
        self.merge(plain(kind, text), views);
    }

    /// Input typed into `id`, labelled `label`, may not have arrived
    /// (#2114): merged as any notice is, for `view`, which it was typed in.
    pub(crate) fn unconfirmed_in(&mut self, view: HolderId, id: SessionAt, label: String) {
        let views = self.among(&[view]);
        let toast = Toast {
            session: Some(id),
            ..plain(Kind::Unconfirmed, label)
        };
        self.merge(toast, views);
    }

    /// An announcement saying `text` for `views`: each one shows it before
    /// any other toast, and before it can go.
    pub(crate) fn announcement(&mut self, views: &[HolderId], text: String) {
        let views = self.among(views);
        self.queue_for(plain(Kind::Announcement, text), views);
    }

    /// Those of `views` there are.
    fn among(&self, views: &[HolderId]) -> Views {
        let there = views.iter().filter(|view| self.views.contains(view));
        there.copied().collect()
    }
}

/// The shown toast as one view has it.
impl Toasts {
    /// The shown toast, if it is for `view`, and when it began, which tells
    /// it from every other.
    pub(crate) fn shown_in(&self, view: HolderId) -> Option<(Instant, &Toast)> {
        let shown = self.shown.as_ref().filter(|shown| shown.meant_for(view))?;
        Some((shown.began, &shown.content))
    }

    /// `view` dismisses the shown toast, if it is for it, in every view
    /// ([`Toasts::dismiss`]). An announcement another view has yet to show
    /// is shown again there.
    pub(crate) fn dismiss_in(&mut self, view: HolderId, now: Instant) {
        if let Some(shown) = self.shown.as_mut().filter(|shown| shown.meant_for(view)) {
            shown.seen.insert(view);
            self.dismiss(now);
        }
    }

    /// The user of some view chose the session `id`: the shown toast goes in
    /// every view if it is about that one, shown in that view or not.
    pub(crate) fn chosen(&mut self, id: &SessionAt, now: Instant) {
        let about = self.shown.as_ref().map(|shown| &shown.content.session);
        if about == Some(&Some(id.clone())) {
            self.dismiss(now);
        }
    }

    /// `view` has no room for the shown toast any more: once no view has,
    /// it goes back to the queue ([`Toasts::requeue`]).
    pub(crate) fn requeue_in(&mut self, view: HolderId, now: Instant) {
        if let Some(shown) = &mut self.shown {
            shown.roomless.insert(view);
            if shown.homeless() {
                self.requeue(now);
            }
        }
    }
}

/// A toast about no session.
fn plain(kind: Kind, label: String) -> Toast {
    Toast {
        kind,
        label,
        ..more()
    }
}

#[cfg(test)]
mod tests {
    //! Contract tests of the queue with several views, on a clock the
    //! tests move, at the web monitor's timings: a toast's text shows at
    //! once, for three seconds, and goes.
    use super::super::timing::tests::ms;
    use super::*;

    const WEB: Timings = Timings {
        border: Duration::ZERO,
        hold: Duration::from_secs(3),
        fade: Duration::ZERO,
    };
    const HOLD: u64 = 3000;

    fn id(last: u8) -> SessionAt {
        let id = format!("00000000-0000-4000-8000-0000000000{last:02x}");
        SessionAt::local(id.parse().unwrap())
    }

    /// A queue with `N` views, the room each has for a toast, and now.
    struct Several<const N: usize> {
        toasts: Toasts,
        views: [HolderId; N],
        room: [bool; N],
        now: Instant,
    }

    /// `N` views, with room for everything.
    fn several<const N: usize>() -> Several<N> {
        let mut last = 0;
        let views = [(); N].map(|()| {
            last += 1;
            HolderId(last)
        });
        let mut toasts = Toasts::new(WEB);
        toasts.part(HolderId::SOLE);
        for view in views {
            toasts.join(view);
        }
        Several {
            toasts,
            views,
            room: [true; N],
            now: climon2_platform::clock::epoch(),
        }
    }

    impl<const N: usize> Several<N> {
        fn frame(&mut self) {
            let (views, room) = (self.views, self.room);
            self.toasts.advance_in(self.now, |view, _| {
                room[views.iter().position(|each| *each == view).unwrap()]
            });
        }

        fn later(&mut self, millis: u64) {
            self.now += ms(millis);
            self.frame();
        }

        /// The label of the toast each view is to show.
        fn shown(&self) -> [Option<&str>; N] {
            let shown = |view| self.toasts.shown_in(view);
            self.views
                .map(|view| shown(view).map(|(_, toast)| toast.label.as_str()))
        }

        /// `view` shows the full title of the shown toast: whether it
        /// rings.
        fn titles(&mut self, view: usize) -> bool {
            let began = self.toasts.shown.as_ref().unwrap().began;
            self.toasts.titled_in(self.views[view], began, self.now)
        }

        fn dismisses(&mut self, view: usize) {
            self.toasts.dismiss_in(self.views[view], self.now);
            self.frame();
        }

        fn requeues(&mut self, view: usize) {
            self.toasts.requeue_in(self.views[view], self.now);
        }

        /// Attention `label`, which `viewer` viewed as it came.
        fn attention(&mut self, episode: u64, label: &str, viewer: Option<usize>) {
            let viewer = viewer.map(|view| self.views[view]);
            let news = News::Attention(episode);
            let label = label.to_owned();
            self.toasts.announced(&id(1), news, label, viewer);
        }

        fn notice(&mut self, view: usize, text: &str) {
            let view = self.views[view];
            self.toasts.notice_in(view, Kind::Notice, text.to_owned());
        }

        fn announcement(&mut self, text: &str) {
            self.toasts.announcement(&self.views, text.to_owned());
        }

        /// The labels waiting, announcements apart.
        fn waiting(&self) -> Vec<&str> {
            let waiting = self.toasts.waiting.iter();
            waiting.map(|queued| queued.toast.label.as_str()).collect()
        }
    }

    /// TST-09 (Library, #2082, #1319): a tip is for every view there was,
    /// shows once one of them has room, and takes no place of the queue. It
    /// gives way for good to an announcement, and goes with its last view.
    #[test]
    fn tst_09_a_tip_is_for_every_view_and_gives_way_to_an_announcement() {
        let tip = |toasts: &mut Toasts| toasts.tip("tip".to_owned(), ms(HOLD));
        let mut two = several::<2>();
        tip(&mut two.toasts);
        two.room = [false, false];
        two.frame();
        assert_eq!(two.shown(), [None; 2]);
        two.room = [false, true];
        two.frame();
        assert_eq!(two.shown(), [Some("tip"); 2]);
        two.announcement("paired");
        two.frame();
        assert_eq!(two.shown(), [Some("tip"); 2], "it began in this frame");
        two.later(1);
        assert_eq!(two.shown(), [Some("paired"); 2]);
        two.room = [true; 2];
        for view in 0..2 {
            two.titles(view);
        }
        two.later(HOLD);
        assert_eq!(two.shown(), [None; 2]);

        two.announcement("revoked");
        tip(&mut two.toasts);
        two.room = [false; 2];
        two.frame();
        let tips = |toast: &Toast| toast.label == "tip";
        two.toasts.advance_in(two.now, |_, toast| tips(toast));
        assert_eq!(two.shown(), [None; 2], "an announcement waits");
        two.toasts.part(two.views[0]);
        assert!(two.toasts.tip.is_some());
        two.toasts.part(two.views[1]);
        assert!(two.toasts.tip.is_none());
    }

    /// H11, BH: news is for every view but the one that viewed it, once: it
    /// is no toast there later either. With no other view it stays
    /// eligible, and a final outcome never comes back.
    #[test]
    fn news_is_for_every_view_but_its_viewer() {
        let mut three = several::<3>();
        three.attention(1, "A", Some(1));
        three.attention(1, "A", None);
        three.frame();
        assert_eq!(three.shown(), [Some("A"), None, Some("A")]);
        assert_eq!(three.waiting(), [""; 0]);

        let mut one = several::<1>();
        one.attention(1, "A", Some(0));
        one.frame();
        assert_eq!(one.shown(), [None]);
        one.attention(1, "A", None);
        one.frame();
        assert_eq!(one.shown(), [Some("A")]);
        let ended = News::Final { succeeded: true };
        for viewer in [Some(one.views[0]), None] {
            let label = "B".to_owned();
            one.toasts.announced(&id(1), ended, label, viewer);
        }
        assert_eq!(one.waiting(), [""; 0]);
    }

    /// WTOAST-02: the three seconds run from the first view to show the
    /// title in full, whichever it is, and only that one is told that its
    /// bell rings. A view that
    /// had no room can show what is left.
    #[test]
    fn a_toasts_time_runs_from_its_first_full_display_in_any_view() {
        let mut three = several::<3>();
        three.room = [false, true, true];
        three.attention(1, "A", None);
        three.frame();
        three.later(60_000);
        assert_eq!(three.shown(), [Some("A"); 3], "nobody has shown it yet");
        assert!(three.titles(2));
        three.now += ms(HOLD - 1);
        assert!(!three.titles(1));
        three.room[0] = true;
        three.frame();
        assert_eq!(three.shown(), [Some("A"); 3]);
        assert!(!three.titles(0));
        three.later(1);
        assert_eq!(three.shown(), [None; 3], "and it is never replayed");
        three.later(HOLD);
        assert_eq!(three.shown(), [None; 3]);
    }

    /// The full title of another toast, or of one that is not for the view,
    /// starts nothing.
    #[test]
    fn a_view_titles_only_the_shown_toast_that_is_for_it() {
        let mut two = several::<2>();
        two.attention(1, "A", Some(0));
        two.frame();
        assert!(!two.titles(0));
        let earlier = two.now - ms(1);
        assert!(!two.toasts.titled_in(two.views[1], earlier, two.now));
        assert!(two.titles(1));
    }

    /// WTOAST-01: a dismissal in any view the toast is for removes it in
    /// all, and the next one shows. A view it is not for dismisses nothing.
    #[test]
    fn a_dismissal_in_one_view_removes_the_toast_in_all() {
        let mut three = several::<3>();
        three.attention(1, "A", Some(1));
        three.attention(2, "B", None);
        three.frame();
        assert!(three.titles(0));
        three.dismisses(1);
        assert_eq!(three.shown(), [Some("A"), None, Some("A")]);
        three.dismisses(2);
        assert_eq!(three.shown(), [Some("B"); 3]);
    }

    /// WTOAST-02: a view with no room for its next toast holds up no other
    /// view, and its own toasts keep their order; with no room anywhere all
    /// of them wait.
    #[test]
    fn a_view_with_no_room_delays_nobody_else() {
        let mut two = several::<2>();
        two.room = [false, true];
        two.notice(0, "own");
        two.attention(1, "A", None);
        two.notice(0, "last");
        two.frame();
        assert_eq!(two.shown(), [Some("A"); 2]);
        assert_eq!(two.waiting(), ["own", "last"]);
        two.titles(1);
        two.later(HOLD);
        assert_eq!(two.shown(), [None; 2]);
        two.room = [true, true];
        two.frame();
        assert_eq!(two.shown(), [Some("own"), None]);

        let mut none = several::<2>();
        none.room = [false; 2];
        none.attention(1, "A", None);
        none.frame();
        assert_eq!(none.shown(), [None; 2]);
        none.room[1] = true;
        none.frame();
        assert_eq!(none.shown(), [Some("A"); 2]);
    }

    /// A view is never shown a later toast of its own ahead of an earlier
    /// one it has no room for: what fits is asked of its first only.
    #[test]
    fn a_views_toasts_keep_their_order() {
        let mut two = several::<2>();
        two.notice(0, "long");
        two.notice(0, "short");
        let fits = |_, toast: &Toast| toast.label == "short";
        two.toasts.advance_in(two.now, fits);
        assert_eq!(two.shown(), [None; 2]);
    }

    /// BH: a toast goes back to the queue only once no view it is for has
    /// room, and a view that parts may be the last that had. A view that
    /// shows it has room again.
    #[test]
    fn a_toast_waits_again_once_no_view_has_room_for_it() {
        let mut three = several::<3>();
        three.room = [true, true, false];
        three.attention(1, "A", None);
        three.frame();
        assert!(three.titles(0));
        three.requeues(0);
        assert_eq!(three.shown(), [Some("A"); 3]);
        assert!(!three.titles(0), "it has room again");
        three.requeues(1);
        assert_eq!(three.shown(), [Some("A"); 3]);
        three.requeues(0);
        assert_eq!(three.shown(), [None; 3]);
        assert_eq!(three.waiting(), ["A"]);
        three.frame();
        assert_eq!(three.shown(), [Some("A"); 3]);
        assert!(!three.titles(1), "no second bell");

        let mut two = several::<2>();
        two.room = [false, true];
        two.attention(1, "A", None);
        two.frame();
        two.toasts.part(two.views[1]);
        assert_eq!(two.shown()[0], Some("A"));
        two.frame();
        assert_eq!(two.shown()[0], None);
        assert_eq!(two.waiting(), ["A"]);
    }

    /// WTOAST-03: an announcement shows at once in every view it is for,
    /// however full the queue; the toast it interrupted then shows for its
    /// full time with no second bell, before those that waited. One
    /// announcement never interrupts another.
    #[test]
    fn an_announcement_interrupts_and_the_toast_returns_for_its_full_time() {
        let mut two = several::<2>();
        for (episode, label) in [(1, "A"), (2, "B"), (3, "C"), (4, "D")] {
            two.attention(episode, label, None);
        }
        two.frame();
        assert!(two.titles(0));
        two.now += ms(HOLD - 1);
        two.announcement("Paired");
        two.announcement("Revoked");
        two.frame();
        assert_eq!(two.shown(), [Some("Paired"); 2]);
        assert!(!two.titles(0));
        assert!(!two.titles(1));
        two.later(HOLD - 1);
        assert_eq!(two.shown(), [Some("Paired"); 2]);
        two.later(1);
        assert_eq!(two.shown(), [Some("Revoked"); 2]);
        two.titles(0);
        two.titles(1);
        two.later(HOLD);
        assert_eq!(two.shown(), [Some("A"); 2]);
        assert!(!two.titles(1), "it rang before");
        two.later(HOLD - 1);
        assert_eq!(two.shown(), [Some("A"); 2]);
        two.later(1);
        assert_eq!(two.shown(), [Some("B"); 2]);
        assert_eq!(two.waiting(), ["C"]);
        assert!(two.toasts.more);
    }

    /// A toast that began in this very frame is not interrupted in it: two
    /// that began at one instant could not be told apart.
    #[test]
    fn a_toast_is_never_interrupted_in_the_frame_it_began_in() {
        let mut two = several::<2>();
        two.attention(1, "A", None);
        two.frame();
        two.announcement("Paired");
        two.frame();
        assert_eq!(two.shown(), [Some("A"); 2]);
        two.later(1);
        assert_eq!(two.shown(), [Some("Paired"); 2]);
    }

    /// WSIGN-09, WTOAST-03: an announcement goes from no view that has yet
    /// to show it, whether its time is over or another view dismissed it,
    /// and holds up no other view meanwhile. Shown everywhere, or in
    /// every view still there, it is over.
    #[test]
    fn an_announcement_is_shown_in_every_view_before_it_goes() {
        for dismissed in [true, false] {
            let mut three = several::<3>();
            three.room = [true, false, true];
            three.announcement("Paired");
            three.attention(1, "A", None);
            three.frame();
            three.titles(2);
            if dismissed {
                three.titles(0);
                three.dismisses(0);
            } else {
                three.titles(0);
                three.later(HOLD);
            }
            assert_eq!(three.shown(), [Some("A"); 3], "{dismissed}");
            three.now += ms(1);
            three.room[1] = true;
            three.frame();
            assert_eq!(three.shown(), [None, Some("Paired"), None]);
            three.titles(1);
            three.later(HOLD);
            assert_eq!(three.shown(), [Some("A"); 3]);
        }
        let mut two = several::<2>();
        two.announcement("Paired");
        two.frame();
        two.dismisses(0);
        assert_eq!(two.shown(), [None, Some("Paired")], "0 has seen it");
        two.dismisses(1);
        assert_eq!(two.shown(), [None; 2]);
    }

    /// An announcement is for the views it names that are there, takes no
    /// place in the queue, and two that say the same are two.
    #[test]
    fn an_announcement_is_for_the_views_it_names() {
        let mut two = several::<2>();
        let named = [two.views[1], HolderId::SOLE];
        two.toasts.announcement(&named, "Paired".to_owned());
        two.toasts.announcement(&named, "Paired".to_owned());
        two.toasts
            .announcement(&[HolderId::SOLE], "None".to_owned());
        assert_eq!(two.toasts.announcements.len(), 2);
        two.frame();
        assert_eq!(two.shown(), [None, Some("Paired")]);
        for (episode, label) in [(1, "A"), (2, "B"), (3, "C")] {
            two.attention(episode, label, None);
        }
        assert_eq!(two.waiting(), ["A", "B", "C"]);
        assert!(!two.toasts.more);
        two.attention(4, "D", None);
        assert!(two.toasts.more);
    }

    /// WTOAST-01: the queue holds three toasts for each view, and one view
    /// that has as many waiting keeps none from the others. Those left out
    /// share one overflow toast, for the views they were for.
    #[test]
    fn the_queue_is_full_only_once_it_is_for_every_view_meant() {
        let mut two = several::<2>();
        two.room = [false, true];
        for text in ["1", "2", "3", "4"] {
            two.notice(0, text);
        }
        assert_eq!(two.waiting(), ["1", "2", "3"]);
        assert_eq!(two.toasts.left_out, Views::from([two.views[0]]));
        two.notice(0, "5");
        for (episode, label) in [(1, "A"), (2, "B"), (3, "C")] {
            two.attention(episode, label, None);
        }
        assert_eq!(two.waiting(), ["1", "2", "3", "A", "B", "C"]);
        two.attention(4, "D", None);
        assert_eq!(two.waiting().len(), 6);
        assert_eq!(two.toasts.left_out, Views::from(two.views));
        for label in ["A", "B", "C", MORE] {
            two.frame();
            assert_eq!(two.shown(), [Some(label); 2]);
            two.titles(1);
            two.now += ms(HOLD);
        }
        assert!(!two.toasts.more);
        two.frame();
        assert_eq!(two.shown(), [None; 2]);
    }

    /// A view's own notice is for it alone. One the same as a toast it is
    /// to be shown already is dropped, and one another view raised is not.
    #[test]
    fn a_notice_is_for_the_view_that_raised_it() {
        let mut two = several::<2>();
        two.notice(0, "Bell on");
        two.notice(0, "Bell on");
        two.notice(1, "Bell on");
        assert_eq!(two.waiting(), ["Bell on"; 2]);
        two.frame();
        assert_eq!(two.shown(), [Some("Bell on"), None]);
        two.toasts.notice(Kind::Notice, "Bell on".to_owned());
        assert_eq!(two.waiting(), ["Bell on"; 2], "for both views");
        two.notice(0, "Bell on");
        two.notice(1, "Bell on");
        assert_eq!(two.waiting().len(), 2);
        two.toasts
            .notice_in(HolderId::SOLE, Kind::Notice, "gone".to_owned());
        assert_eq!(two.waiting().len(), 2);
    }

    /// WTOAST-02, WCLIP-02: a view that comes, or comes back, is shown
    /// nothing raised before it did. One that parts takes what only it was
    /// to show with it, the overflow toast too, and leaves the rest. With
    /// no view at all nothing waits for the next one.
    #[test]
    fn a_view_is_shown_only_what_was_raised_while_it_was_there() {
        let mut three = several::<3>();
        let late = three.views[2];
        three.toasts.part(late);
        three.attention(1, "A", None);
        three.attention(2, "B", None);
        three.toasts.join(late);
        three.attention(3, "C", None);
        three.frame();
        assert_eq!(three.shown(), [Some("A"), Some("A"), None]);
        three.titles(0);
        three.later(HOLD);
        assert_eq!(three.shown(), [Some("B"), Some("B"), None]);
        three.titles(0);
        three.later(HOLD);
        assert_eq!(three.shown(), [Some("C"); 3]);

        let mut two = several::<2>();
        for text in ["1", "2", "3", "4"] {
            two.notice(0, text);
        }
        two.notice(1, "own");
        two.toasts
            .announcement(&two.views[..1], "Paired".to_owned());
        two.toasts.part(two.views[0]);
        assert_eq!(two.waiting(), ["own"]);
        assert!(!two.toasts.more);
        assert!(two.toasts.announcements.is_empty());
        two.frame();
        assert_eq!(two.shown(), [None, Some("own")]);
        two.toasts.part(two.views[1]);
        assert!(two.toasts.shown().is_none());
        two.toasts.copied(&id(1), None, ("copied".to_owned(), None));
        assert!(!two.toasts.more);
        two.toasts.join(two.views[1]);
        two.frame();
        assert_eq!(two.shown(), [None; 2]);
    }

    /// The overflow toast stays while a view it is for does.
    #[test]
    fn the_overflow_toast_outlasts_one_of_its_views() {
        let mut two = several::<2>();
        for (episode, label) in [(1, "A"), (2, "B"), (3, "C"), (4, "D")] {
            two.attention(episode, label, None);
        }
        two.toasts.part(two.views[0]);
        assert!(two.toasts.more);
        assert_eq!(two.toasts.left_out, Views::from([two.views[1]]));
    }

    /// WTOAST-02: what is raised while there is no view at all, its
    /// attention too, was announced: a view that comes later is not shown
    /// it when it is announced again.
    #[test]
    fn what_nobody_was_there_for_is_shown_to_nobody_later() {
        let mut none = several::<0>();
        none.attention(1, "A", None);
        let late = HolderId(9);
        none.toasts.join(late);
        none.attention(1, "A", None);
        assert_eq!(none.waiting(), [""; 0]);
        none.attention(2, "B", None);
        assert_eq!(none.waiting(), ["B"]);
    }
}
