//! A page that connects again by itself comes back to its session (#1388;
//! ADR 0019; resolutions #239, items 5 to 7, and #238, item 12): the loop
//! names here which page a web view is and the session that it showed last
//! ([`crate::showing::Ask::Returns`]).
//!
//! - While the web view that the page had before is still there, away for
//!   its grace (`grace`) or not found lost yet, the new web view gets its
//!   holder of the library's, when that has the session selected that the
//!   page names. The library hears of no change of holder, only that this
//!   one is there again for toasts, so the session
//!   changes hands for nobody: no control is asked for, and no other web
//!   view and no other client sees anything. Everything else of the new
//!   web view is its own, so it is told its `selection` and sent a `show`
//!   as any new one, and nothing that waited for the one before.
//! - Once that web view is gone, its session was yielded, or went to
//!   another web view. The page is then the holder again that it was
//!   (`climon2_monitor`, `Monitor::rejoin`), and comes back to the session
//!   (`Choice::Return`). Whether it is taken back is the library's to say:
//!   only when no other web view and no other client had it since. If not,
//!   the web view has it selected and shows the take control screen.
//! - A web view that is not known to be such a page, as after the web
//!   monitor was started again, is a holder that held nothing: it takes
//!   nothing, and shows the take control screen.
//!
//! A page is known by the identifier that it made for itself and by its
//! paired browser ([`Page`]), so another tab of that browser is another
//! page, and has no part in what this one held.
//!
//! What the user of the page did last stands: nothing here is a choice, so
//! no attention is acknowledged by it.
use super::viewers::{Sessions, Viewer, Viewers};
use crate::showing::{Exchange, Page, Viewing};
use std::collections::VecDeque;

/// The most pages remembered whose web views are gone. Of one that was
/// forgotten for want of room the session is not taken back by itself.
const MOST: usize = 64;

/// The pages whose web views are gone, each with its latest web view that
/// is and the library's holder which that was, the one that went first first.
#[derive(Debug)]
pub(super) struct Gone<H>(VecDeque<(Page, Viewing, H)>);

impl<H> Default for Gone<H> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<H> Gone<H> {
    /// The web view `view` of `page`, which was `holder`, is gone. The page
    /// is what its latest web view was, also when an older one is found
    /// lost only after that.
    fn remember(&mut self, page: Page, view: Viewing, holder: H) {
        let known = self.0.iter().position(|(gone, ..)| *gone == page);
        let earlier = known.and_then(|at| self.0.remove(at));
        let later = earlier.filter(|(_, other, _)| *other > view);
        self.0.push_back(later.unwrap_or((page, view, holder)));
        if self.0.len() > MOST {
            self.0.pop_front();
        }
    }

    /// The holder that `page` was, which is there again.
    fn take(&mut self, page: &Page) -> Option<H> {
        let at = self.0.iter().position(|(gone, ..)| gone == page)?;
        self.0.remove(at).map(|(.., holder)| holder)
    }
}

impl<H: Copy + Eq> Viewers<H> {
    /// The web view `view` is `page`.
    pub(super) fn is(&mut self, view: Viewing, page: Page) {
        if let Some(viewer) = self.views.get_mut(&view) {
            viewer.page = Some(page);
        }
    }

    /// The web view `view`, which was `viewer`, is gone.
    /// One that was lost before it came back to anything is not what its
    /// page was: the page stays the holder that it was before.
    pub(super) fn gone(&mut self, view: Viewing, viewer: Viewer<H>) {
        if let Some(page) = viewer.page.filter(|_| viewer.returning.is_none()) {
            self.gone.remember(page, view, viewer.holder);
        }
    }

    /// The web views that the page of `view` had before and that are still
    /// there, the latest last, each with its holder.
    fn before(&self, view: Viewing) -> Vec<(Viewing, H)> {
        let page = self
            .views
            .get(&view)
            .and_then(|viewer| viewer.page.as_ref());
        let earlier = self.views.range(..view);
        let same = earlier.filter(|(_, viewer)| page.is_some() && viewer.page.as_ref() == page);
        same.map(|(before, viewer)| (*before, viewer.holder))
            .collect()
    }

    /// The page of the web view `view` connected again by itself, and is to
    /// come back to `session`. A web view that it had before is away from
    /// now on, if it was not: its connection is of no use to anybody.
    pub(super) fn returns<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        session: String,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        if let Some(viewer) = self.views.get_mut(&view) {
            viewer.returning = Some(session);
            viewer.coming = true;
        }
        for (before, holder) in self.before(view) {
            if !self.lingers(before, holder, sessions) {
                self.parts(before, holder, sessions, exchange);
            }
        }
    }

    /// Every web view that is to come back to its session does, once it is
    /// known whether it can. That is done after a step of the monitor, in
    /// which a web view that is away had its session covered: so nothing
    /// that its user was still to be told of by viewing it is acknowledged
    /// by the return.
    pub(super) fn come_back<S: Sessions<Holder = H>>(
        &mut self,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        let returning = self.views.iter().filter_map(|(view, viewer)| {
            let session = viewer.returning.clone()?;
            Some((*view, session))
        });
        for (view, session) in returning.collect::<Vec<_>>() {
            let back = self.resumes(view, &session, sessions, exchange);
            if let Some(viewer) = self.views.get_mut(&view) {
                viewer.returning.take_if(|_| back);
            }
        }
    }

    /// The page of the web view `view` comes back to `session`. False while
    /// it is not known yet whether it can.
    fn resumes<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        session: &str,
        sessions: &mut S,
        exchange: &Exchange,
    ) -> bool {
        for (before, holder) in self.before(view) {
            if sessions.standing(holder).session.as_deref() == Some(session) {
                self.views.remove(&before);
                exchange.forget(before);
                self.becomes(view, holder, sessions);
                sessions.resize(holder, self);
                return true;
            }
            self.parts(before, holder, sessions, exchange);
        }
        let was = self
            .views
            .get(&view)
            .and_then(|viewer| viewer.page.as_ref());
        if let Some(holder) = was.and_then(|page| self.gone.take(page)) {
            self.becomes(view, holder, sessions);
        }
        let viewer = self.views.get(&view);
        viewer.is_none_or(|viewer| sessions.come_back(viewer.holder, session, self))
    }

    /// The web view `view` is the library's `holder` from now on, which is
    /// there again: the toasts that are raised from now on are for it. The
    /// holder that it joined as selected nothing, and parts.
    fn becomes<S: Sessions<Holder = H>>(&mut self, view: Viewing, holder: H, sessions: &mut S) {
        if let Some(viewer) = self.views.get_mut(&view) {
            sessions.rejoin(holder);
            sessions.part(std::mem::replace(&mut viewer.holder, holder));
        }
    }

    /// Every web view that came back has its `selection` by now, as far as
    /// it is known: the loop tells it.
    pub(super) fn came(&mut self, exchange: &Exchange) {
        for (view, viewer) in &mut self.views {
            if std::mem::take(&mut viewer.coming) {
                exchange.came(*view);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // WLOSS-10 of the web monitor acceptance documents, in the crate,
    // against a monitor library that the test plays and against a monitor
    // of a home of the test's own. Each expectation is written from that
    // row, from ADR 0019, resolutions #239 (items 5 to 7) and #238 (item
    // 12), and from the web view protocol's Hello section. Whether a
    // session is taken back once a holder parted is the library's to
    // decide, and is proved in its own crate.
    use super::super::{
        library::HolderId,
        stepped::Stepped,
        tests::{LOCAL, monitor, uncertain},
        viewers::{
            Standing, Unrestored,
            tests::{
                BUDGET, OTHER, SESSION, SIZE, Shown, answered, controlled, keys, restored,
                selection, show,
            },
        },
    };
    use super::*;
    use crate::showing::{
        Ask, Drew, Line, Presence, Report, Request, Said,
        coming_tests::{elsewhere, page, viewing},
        tests::VIEWED,
    };
    use climon2_test_term::give_up;

    /// A session that this web monitor does not control, or that another
    /// web view holds.
    fn placeholder(session: &str) -> Standing {
        Standing {
            session: Some(session.to_owned()),
            view: "placeholder",
            control: Some("not_controlling"),
            message: Some("This session is not controlled here.".to_owned()),
            period: None,
            restoring: false,
        }
    }

    /// The page `of` connects to `shown` again by itself, and names
    /// `session`.
    fn returns(shown: &Shown, of: Page, session: &str) -> Line {
        let line = shown.exchange.line(VIEWED);
        line.ask(Ask::Page(of));
        line.returns(session);
        line
    }

    fn said(line: &Line) -> Vec<String> {
        let said = std::iter::from_fn(|| line.next(usize::MAX));
        said.map(|said| match said {
            Said::Show { message, .. } => message,
            Said::Bytes(bytes) => String::from_utf8(bytes).unwrap(),
        })
        .collect()
    }

    /// The page `a` shows [`SESSION`] and drew it. What was asked of the
    /// library for that is read.
    fn shown() -> Shown {
        let mut shown = Shown::painted();
        assert_eq!(shown.asks([Ask::Page(page("a"))]), [""; 0]);
        shown
    }

    /// WLOSS-10, WSEL-04 (Y8): a page is back while its web view is away,
    /// or before anybody found that lost. The new web view is the holder
    /// that the one before was, so nobody sees the session change hands:
    /// the library is asked for no session and no control. The web view is
    /// told its `selection` and sent a `show` of its own numbering, once,
    /// and what is typed on an older one reaches nothing. Nothing is kept
    /// for the web view before.
    #[test]
    fn wloss_10_a_page_that_is_back_in_time_is_the_holder_it_was() {
        for found in [true, false] {
            let mut shown = shown();
            if found {
                shown.line.lingers();
                shown.turn();
                assert_eq!(shown.played.asked(), ["lapse 1"]);
            }
            shown.played.restores.insert(1, restored(SIZE, b"back"));
            let line = returns(&shown, page("a"), SESSION);
            assert!(line.comes());
            shown.turn();
            let lapse = (!found).then_some("lapse 1");
            let restoration = format!("restoration 1 {BUDGET}");
            let expected = ["join 2", "resize 2: Undrawn true Some((80, 24))"]
                .into_iter()
                .chain(lapse)
                .chain([
                    "rejoin 1",
                    "part 2",
                    "resize 1: Undrawn true Some((80, 24))",
                ])
                .chain([restoration.as_str()]);
            assert_eq!(shown.played.asked(), expected.collect::<Vec<_>>());
            assert!(!line.comes(), "the loop tells it");
            assert_eq!(selection(&line)["session"], SESSION);
            assert_eq!(selection(&line)["control"], "controlling");
            assert_eq!(said(&line), [show(1, SESSION, SIZE), "back".into()]);
            assert_eq!(answered(&shown.views, 1), "Undrawn true Some((80, 24))");
            assert_eq!(shown.views.views.len(), 1);
            assert!(!shown.line.kept());

            line.ask(keys(1, "early"));
            shown.turn();
            assert_eq!(shown.played.asked(), [""; 0], "not drawn yet");
            line.ask(Ask::Drew(Drew::Whole(1)));
            line.ask(keys(1, "mine"));
            shown.turn();
            let typed = "Keys 1 mine: Viewed true Some((80, 24))";
            assert_eq!(shown.played.asked(), [typed], "once, and nothing else");

            // It is a web view as any other: lost again, it has its grace.
            line.lingers();
            shown.turn();
            assert_eq!(shown.played.asked(), ["lapse 1"]);
            let again = returns(&shown, page("a"), SESSION);
            shown.turn();
            assert_eq!(selection(&again)["view"], "live");
            assert!(!line.kept() && again.kept());
        }
    }

    /// The web view that is away is covered in the step before the page
    /// has its session back, also when nobody had found it lost: an
    /// acknowledgement that still waited for the session to be viewed ends
    /// there, and the return makes none.
    #[test]
    fn wloss_10_a_session_is_covered_before_its_page_has_it_back() {
        let mut shown = shown();
        assert_eq!(answered(&shown.views, 1), "Viewed true Some((80, 24))");
        let _line = returns(&shown, page("a"), SESSION);
        shown.turn();
        assert_eq!(shown.played.stepped, "[Covered, Undrawn]");
        let asked = shown.played.asked();
        assert!(!asked.iter().any(|asked| asked.starts_with("acknowledge")));
    }

    /// Two tabs of one browser, one that shows the session and one that
    /// shows its take control screen, come back at once, the other tab
    /// first. Each is the page it was: the session goes to the tab that
    /// had it, whichever is first, and the other shows the take control
    /// screen again. The same page of another browser is another page.
    #[test]
    fn wloss_10_another_tab_has_no_part_in_what_a_page_held() {
        for other in [page("b"), elsewhere("a")] {
            let mut shown = shown();
            shown.line.lingers();
            let second = returns(&shown, other.clone(), SESSION);
            shown.played.steps = vec![(2, placeholder(SESSION))];
            shown.turn();
            let asked = shown.played.asked();
            assert_eq!(
                asked[2..],
                ["resize 2: Undrawn true Some((80, 24))", "come back 2 0b7c"][..],
                "{asked:?}"
            );
            assert_eq!(selection(&second)["view"], "placeholder");
            assert_eq!(said(&second), [""; 0]);
            assert!(shown.line.kept(), "its grace goes on");

            let first = returns(&shown, page("a"), SESSION);
            shown.turn();
            assert_eq!(selection(&first)["view"], "live");
            assert_eq!(selection(&second)["view"], "placeholder");
        }
    }

    /// A page gets back only the session that it names. When its web view
    /// before holds another, that one is let go of, and the page comes
    /// back to the one it names as any page does whose web view is gone.
    #[test]
    fn wloss_10_a_page_gets_no_other_session_than_it_names() {
        let mut shown = shown();
        shown.line.lingers();
        shown.turn();
        shown.played.asked();
        let line = returns(&shown, page("a"), OTHER);
        let gone = vec![(1, placeholder(OTHER))];
        shown.played.passes.push_back(gone);
        shown.turn();
        let asked = shown.played.asked();
        let expected = [
            "join 2",
            "resize 2: Undrawn true Some((80, 24))",
            "part 1",
            "resize 2: Undrawn true Some((80, 24))",
            "rejoin 1",
            "part 2",
            "come back 1 0b7d",
        ];
        assert_eq!(asked, expected);
        assert_eq!(selection(&line)["session"], OTHER);
        assert!(!shown.line.kept());
    }

    /// WLOSS-10: once its web view is gone, a page is the holder again that
    /// it was, and comes back to the session it names. The library says how
    /// that stands. A web view that held nothing as it was lost is gone at
    /// once, and its page the same. So is a page known whose web view went
    /// without a grace.
    #[test]
    fn wloss_10_a_page_that_is_back_too_late_is_the_holder_it_was() {
        for back in [controlled(SESSION, (3, 1)), placeholder(SESSION)] {
            for lingers in [true, false] {
                let mut shown = shown();
                if lingers {
                    shown.line.lingers();
                    shown.turn();
                }
                shown.line = shown.exchange.line(VIEWED);
                shown.turn();
                assert!(shown.played.asked().contains(&"part 1".to_owned()));
                shown.played.stands.clear();
                let line = returns(&shown, page("a"), SESSION);
                shown.turn();
                shown.played.stands.insert(1, back.clone());
                let asked = shown.played.asked();
                assert_eq!(asked[0], "join 3");
                assert_eq!(asked[2..], ["rejoin 1", "part 3", "come back 1 0b7c"]);
                shown.turn();
                assert_eq!(selection(&line)["view"], back.view);
                shown.turn();
                let asked = shown.played.asked();
                assert!(!asked.iter().any(|asked| asked.starts_with("come")));
            }
        }
    }

    /// A page that is not known, as after the web monitor was started
    /// again, is the holder that it joined as: the library is asked for its
    /// session, and knows of nothing that this one held.
    #[test]
    fn wloss_10_a_page_that_is_not_known_held_nothing() {
        let mut shown = Shown::new();
        let line = returns(&shown, page("a"), SESSION);
        shown.turn();
        let asked = shown.played.asked();
        assert_eq!(asked[2..], ["come back 2 0b7c"]);
        assert_eq!(selection(&line)["view"], "none", "it is not listed");
        assert!(!line.comes());
    }

    /// While the monitor still looks for its sessions the page is told how
    /// things are, and comes back once that is over. A session that its
    /// user chooses meanwhile comes first, for good.
    #[test]
    fn wloss_10_a_page_waits_for_its_session_until_its_user_chooses() {
        for chooses in [false, true] {
            let mut shown = Shown::new();
            shown.played.looks = true;
            let line = returns(&shown, page("a"), SESSION);
            shown.turn();
            assert_eq!(shown.played.asked()[2..], ["come back 2 0b7c"]);
            assert!(!line.comes(), "it is not kept waiting");
            shown.turn();
            assert_eq!(shown.played.asked(), ["come back 2 0b7c"]);
            if chooses {
                line.ask(Ask::Request(Request::Select(OTHER.to_owned())));
            }
            shown.played.looks = false;
            shown.turn();
            let last = if chooses {
                "select 2 0b7d"
            } else {
                "come back 2 0b7c"
            };
            assert_eq!(shown.played.asked(), [last]);
            shown.turn();
            assert_eq!(shown.played.asked(), [""; 0]);
        }
    }

    /// A connection that is lost in the moment it came is not what the page
    /// was: the page is still the holder it was before.
    #[test]
    fn wloss_10_a_connection_that_ends_at_once_loses_the_page_nothing() {
        let mut shown = shown();
        shown.line = shown.exchange.line(VIEWED);
        shown.turn();
        drop(returns(&shown, page("a"), SESSION));
        shown.turn();
        shown.played.asked();
        let _line = returns(&shown, page("a"), SESSION);
        shown.turn();
        let asked = shown.played.asked();
        assert_eq!(asked[2..5], ["rejoin 1", "part 4", "come back 1 0b7c"]);
    }

    /// A session whose screen no longer fits comes back as one that is too
    /// large, and stays its page's.
    #[test]
    fn wloss_10_a_session_that_became_too_large_comes_back_saying_so() {
        let mut shown = shown();
        shown.line.lingers();
        shown.turn();
        shown.played.restores.insert(1, Err(Unrestored::TooLarge));
        let line = returns(&shown, page("a"), SESSION);
        shown.turn();
        assert_eq!(selection(&line)["session"], SESSION);
        assert_eq!(selection(&line)["view"], "too_large");
        assert_eq!(selection(&line)["control"], "controlling");
        assert_eq!(said(&line), [""; 0]);
    }

    /// Only so many pages are remembered: the one that went first is
    /// forgotten first, and one that is back is remembered no more.
    #[test]
    fn a_page_that_went_long_ago_is_forgotten() {
        let mut gone = Gone::default();
        for number in 0..=64 {
            gone.remember(page(&number.to_string()), viewing(number), number);
        }
        assert_eq!(gone.0.len(), 64);
        assert_eq!(gone.take(&page("0")), None);
        assert_eq!(gone.take(&page("64")), Some(64));
        assert_eq!(gone.take(&page("64")), None);
        gone.remember(page("1"), viewing(65), 7);
        gone.remember(page("1"), viewing(1), 8);
        assert_eq!(gone.take(&page("1")), Some(7), "what it was last");
        assert_eq!(gone.take(&page("1")), None);
    }

    /// A page showed no session, connected again by itself, and its user
    /// chose one. Lost once more, it is the web view that had the session
    /// and not the older one, whose loss is found later or was found long
    /// ago.
    #[test]
    fn wloss_10_a_page_is_what_it_was_on_its_latest_connection() {
        for found in [false, true] {
            let mut shown = Shown::new();
            shown.asks([Ask::Page(page("a"))]);
            let older = std::mem::replace(&mut shown.line, shown.exchange.line(VIEWED));
            let older = (!found).then_some(older);
            shown.asks([
                Ask::Page(page("a")),
                Ask::Request(Request::Select(SESSION.to_owned())),
            ]);
            shown.played.stands.insert(2, controlled(SESSION, (3, 1)));
            shown.line = shown.exchange.line(VIEWED);
            shown.turn();
            shown.played.stands.clear();
            shown.played.asked();
            let _line = returns(&shown, page("a"), SESSION);
            shown.turn();
            let asked = shown.played.asked();
            assert!(asked.contains(&"rejoin 2".to_owned()), "{asked:?}");
            drop(older);
        }
    }

    /// With the monitor library itself, whose one session is not
    /// connected: a page comes back to it, and to none when it is not
    /// listed, once the monitor has looked.
    #[test]
    fn wloss_10_a_page_comes_back_to_a_listed_session_once_the_monitor_has_looked() {
        for (session, selected) in [(LOCAL, true), (SESSION, false)] {
            let (_folder, monitor) = monitor(uncertain);
            let mut stepped = Stepped::new(monitor);
            let mut views = Viewers::<HolderId>::new(BUDGET);
            let exchange = Exchange::default();
            assert!(!stepped.come_back(HolderId::SOLE, session, &views));
            let covered = Report {
                presence: Presence::Covered,
                ..VIEWED
            };
            let line = exchange.line(covered);
            line.ask(Ask::Page(page("a")));
            line.returns(session);
            give_up::wait_for("the first look for sessions to end", || {
                views.turn(&mut stepped, &exchange);
                stepped.monitor.starting().is_none().then_some(())
            });
            views.turn(&mut stepped, &exchange);
            let told = selection(&line);
            assert_eq!(told["session"] == LOCAL, selected, "{told}");

            // Its web view goes, and the page is that holder again.
            let holders = stepped.monitor.holders();
            drop(line);
            views.turn(&mut stepped, &exchange);
            assert_ne!(stepped.monitor.holders(), holders);
            let line = exchange.line(covered);
            line.ask(Ask::Page(page("a")));
            line.returns(session);
            views.turn(&mut stepped, &exchange);
            assert_eq!(stepped.monitor.holders(), holders);
            assert_eq!(selection(&line), told);
        }
    }
}
