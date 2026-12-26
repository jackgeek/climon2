//! The shown toast in each of a consumer's views (#1319): what a view asks
//! of the one toast queue, and what it says of the toast it shows. Every
//! view that joined is one of them, whether or not it has selected a
//! session.
use super::*;
use crate::toast::Toast;

impl Monitor {
    /// The toast `holder`'s view is to show now, where it has room, and
    /// when it began, which tells it from every other toast: none while
    /// none shows, or the one that does is not for it (#1319).
    pub fn toast_for(&self, holder: HolderId) -> Option<(Instant, &Toast)> {
        self.toasts.shown_in(holder)
    }

    /// [`Monitor::titled`] in `holder`'s view (#1319): its hold runs in
    /// every view from the first one that showed it in full, and only that
    /// one hears of its bell as an event. Where else it rings,
    /// [`Monitor::bell_for`] says. Each view says so once, a later one too:
    /// an announcement is over only once every view has.
    pub fn titled_for(&mut self, holder: HolderId, toast: Instant, now: Instant) -> Vec<Event> {
        if self.toasts.titled_in(holder, toast, now) {
            self.events.push(Event::Bell);
        }
        self.events()
    }

    /// Whether a bell is to ring in `holder`'s view that was not asked for
    /// yet (#1401), for a consumer with several views. The bell of a toast
    /// rings once in each view that has room for it as the first of them
    /// shows it in full, and in no other view later.
    pub fn bell_for(&mut self, holder: HolderId) -> bool {
        self.toasts.bell_in(holder)
    }

    /// `holder`'s view keeps its toasts back for a while, as in Snapshot
    /// mode (toasts.md, "Behind dialogs and in Snapshot mode"): the bell of
    /// each that waits for it rings there now ([`Monitor::bell_for`]), and
    /// not again once that toast shows. To be said again whenever another
    /// toast may wait.
    pub fn holds_for(&mut self, holder: HolderId) {
        self.toasts.held_in(holder);
    }
}

#[cfg(test)]
mod tests {
    //! Contract tests through the monitor's actions, with two views that
    //! answer for themselves, on a clock the tests move.
    use super::*;
    use crate::{
        Presence,
        clipboard::{Heard, tests::made},
        monitor::{
            choosing::tests::AT,
            showing::tests::{Two, now, two},
        },
        toast::Kind,
    };

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    /// When a toast begun at once has its text drawn, and when that has
    /// been held and gone ([`Timings::default`]).
    const DRAWN: u64 = 400;
    const GONE: u64 = 3100;

    impl Two {
        fn at(&mut self, millis: u64) {
            self.monitor.frame(now() + ms(millis), &self.views);
        }

        fn reports(&mut self, at: &SessionAt, state: registry::State, episode: Option<u64>) {
            let status = registry::Status {
                state,
                changed: AT,
                episode,
            };
            let status = ClientEvent::Report(Report::Status(status));
            self.monitor.report(at, status, AT, &self.views);
        }

        fn needs_attention(&mut self, at: &SessionAt, episode: u64) {
            self.reports(at, registry::State::NeedsAttention, Some(episode));
        }

        /// What each view is to show now.
        fn toasts(&self) -> [Option<Kind>; 2] {
            let shown = |holder| self.monitor.toast_for(holder);
            self.holders
                .map(|holder| shown(holder).map(|(_, toast)| toast.kind))
        }

        fn began(&self, view: usize) -> Instant {
            self.monitor.toast_for(self.holders[view]).unwrap().0
        }

        /// `view` has shown the full title of the toast that `began`.
        fn titles(&mut self, view: usize, began: Instant, millis: u64) -> Vec<Event> {
            let (holder, at) = (self.holders[view], now() + ms(millis));
            self.monitor.titled_for(holder, began, at)
        }

        fn toasting(&mut self, view: usize, toasting: Toasting, millis: u64) -> Vec<Event> {
            let action = Action::Look(Look::Toast(toasting));
            let (holder, at) = (self.holders[view], now() + ms(millis));
            self.monitor.act_for(holder, action, at, &self.views)
        }

        /// The two views show Alpha and Beta, both viewed.
        fn viewing(&mut self) -> [SessionAt; 2] {
            let each = self.showing();
            for (view, at) in each.iter().enumerate() {
                let holder = self.holders[view];
                assert_eq!(self.monitor.viewed(holder, &self.views), Some(at));
            }
            each
        }
    }

    const ATTENTION: Option<Kind> = Some(Kind::Attention);
    const COPY: Option<Kind> = Some(Kind::Copy);

    /// H11, BH (Library): attention a session raises while its holder views
    /// it is a toast in the other view only. Raised while its holder only
    /// holds it, it is a toast in both.
    #[test]
    fn attention_is_a_toast_in_every_view_but_the_one_viewing_it() {
        let mut views = two(Returning::Retake);
        let [alpha, _] = views.viewing();
        views.needs_attention(&alpha, 1);
        views.at(0);
        assert_eq!(views.toasts(), [None, ATTENTION]);
        views.at(1);
        assert_eq!(views.toasts(), [None, ATTENTION], "never toasted twice");

        let mut views = two(Returning::Retake);
        let [alpha, _] = views.viewing();
        views.views.views[0].presence.set(Presence::Glanced);
        views.needs_attention(&alpha, 1);
        views.at(0);
        assert_eq!(views.toasts(), [ATTENTION; 2]);
    }

    /// H11 (Library): with no other view, attention seen while viewed waits
    /// until its holder looks elsewhere, as in the terminal interface; and
    /// a view that has selected nothing is shown the toasts of every
    /// session.
    #[test]
    fn a_view_that_holds_nothing_is_shown_every_toast() {
        let mut views = two(Returning::Retake);
        let [alpha, _] = views.viewing();
        views.monitor.part(views.holders[1]);
        views.needs_attention(&alpha, 1);
        views.at(0);
        assert_eq!(views.toasts(), [None; 2]);
        views.views.views[0].presence.set(Presence::Glanced);
        views.at(1);
        assert_eq!(views.toasts(), [ATTENTION, None]);
        views.toasting(0, Toasting::Dismiss, 1);
        let browsing = views.monitor.join(Returning::Retake);
        views.needs_attention(&alpha, 2);
        views.at(1);
        let (_, toast) = views.monitor.toast_for(browsing).unwrap();
        assert_eq!(toast.session.as_ref(), Some(&alpha));
        assert_eq!(views.monitor.selected_for(browsing), None);
    }

    /// WCLIP-01 (Library): a copy is a toast in every view, its viewing
    /// holder's included.
    #[test]
    fn a_copy_is_a_toast_in_every_view() {
        let mut views = two(Returning::Retake);
        let [alpha, _] = views.viewing();
        let notice = ClientEvent::Copy(Heard::Notice(made(1, 6)));
        views.monitor.report(&alpha, notice, AT, &views.views);
        views.at(0);
        assert_eq!(views.toasts(), [COPY; 2]);
    }

    /// WLINK-02 (Library): a link toast that one view's consumer asks for is
    /// a toast in every view, with its relay beside the label of the state.
    #[test]
    fn a_link_toast_is_a_toast_in_every_view() {
        let mut views = two(Returning::Retake);
        views.viewing();
        let lost = crate::SessionState::LinkLost;
        views.toasting(1, Toasting::Link("laptop".to_owned(), lost), 0);
        views.at(0);
        assert_eq!(views.toasts(), [Some(Kind::Link(lost)); 2]);
        let (_, toast) = views.monitor.toast_for(views.holders[0]).unwrap();
        let said = (toast.machine.as_deref(), toast.label.as_str());
        assert_eq!(said, (Some("laptop"), "Link lost"));
    }

    /// WTOAST-01 (Library): a dismissal in one view removes the toast in
    /// both, and asks nothing of any session.
    #[test]
    fn a_dismissal_in_one_view_is_one_in_all_and_acknowledges_nothing() {
        let mut views = two(Returning::Retake);
        let [alpha, _] = views.viewing();
        views.views.views[0].presence.set(Presence::Glanced);
        views.needs_attention(&alpha, 1);
        views.at(0);
        views.asked();
        views.toasting(1, Toasting::Dismiss, 0);
        views.at(0);
        assert_eq!(views.toasts(), [None; 2]);
        views.frame();
        assert_eq!(views.asked(), []);
        assert!(!views.monitor.registry.pending().is_empty());
    }

    /// WTOAST-02 (Library): a toast is held from its first full display in
    /// any view, whose view alone hears of the bell.
    #[test]
    fn the_first_view_to_show_a_toast_starts_its_time_and_hears_its_bell() {
        let mut views = two(Returning::Retake);
        let [alpha, _] = views.viewing();
        views.views.views[0].presence.set(Presence::Glanced);
        views.needs_attention(&alpha, 1);
        views.at(0);
        let began = views.began(0);
        assert_eq!(views.titles(1, began, DRAWN), [Event::Bell]);
        assert_eq!(views.titles(0, began, DRAWN + 1500), []);
        views.at(GONE - 1);
        assert_eq!(views.toasts(), [ATTENTION; 2]);
        views.at(GONE);
        assert_eq!(views.toasts(), [None; 2]);
    }

    /// WTOAST-02 (Library): each view says what fits it, so one with no
    /// room keeps no toast from the other; and only a toast that covers a
    /// session in its own holder's view keeps it from being viewed.
    #[test]
    fn a_views_room_and_what_a_toast_covers_are_its_own() {
        let mut views = two(Returning::Retake);
        let [alpha, beta] = views.viewing();
        views.views.views[0].room.set(false);
        views.views.views[0].covers.set(true);
        views.views.views[1].covers.set(true);
        views.toasting(0, Toasting::Notice(Kind::Notice, "Bell on".to_owned()), 0);
        views.needs_attention(&alpha, 1);
        views.at(0);
        assert_eq!(views.toasts(), [None, ATTENTION]);
        let viewed = |views: &Two| {
            let each = views.holders;
            each.map(|holder| views.monitor.viewed(holder, &views.views).cloned())
        };
        assert_eq!(viewed(&views), [Some(alpha), None]);
        views.act(1, Action::Choose(Choice::Select(beta.clone())));
        views.at(0);
        assert_eq!(views.toasts(), [None; 2], "Enter dismissed what covered");
        assert_eq!(viewed(&views)[1], Some(beta));
    }

    /// Enter in a view dismisses what covers its own session there and, in
    /// every view, a toast about the session it goes to, which that view
    /// may not be shown (#1137). It leaves any other.
    #[test]
    fn enter_dismisses_the_toast_of_its_session_and_leaves_another_that_covers_nothing() {
        let mut views = two(Returning::Retake);
        let [alpha, beta] = views.viewing();
        views.needs_attention(&beta, 1);
        views.at(0);
        assert_eq!(views.toasts(), [ATTENTION, None], "its holder views it");
        views.act(0, Action::Choose(Choice::Select(alpha.clone())));
        views.at(0);
        assert_eq!(views.toasts(), [ATTENTION, None], "about another");
        views.act(1, Action::Choose(Choice::Select(beta.clone())));
        views.at(0);
        assert_eq!(views.toasts(), [None; 2]);
        views.needs_attention(&beta, 2);
        views.at(0);
        views.views.views[0].covers.set(true);
        views.act(0, Action::Choose(Choice::Select(alpha)));
        views.at(0);
        assert_eq!(views.toasts(), [None; 2], "in the way");
    }

    /// WTOAST-03 (Library): an announcement interrupts in the views it
    /// names, and the toast it interrupted then shows for its full time
    /// with no second bell.
    #[test]
    fn an_announcement_interrupts_in_the_views_it_names() {
        let mut views = two(Returning::Retake);
        let [alpha, _] = views.viewing();
        views.views.views[0].presence.set(Presence::Glanced);
        views.needs_attention(&alpha, 1);
        views.at(0);
        let began = views.began(0);
        assert_eq!(views.titles(0, began, DRAWN), [Event::Bell]);
        let paired = Toasting::Announce(vec![views.holders[1]], "Paired".to_owned());
        views.toasting(0, paired, 1000);
        views.at(1000);
        assert_eq!(views.toasts(), [None, Some(Kind::Announcement)]);
        let began = views.began(1);
        assert_eq!(views.titles(1, began, 1000 + DRAWN), []);
        views.at(1000 + GONE);
        assert_eq!(views.toasts(), [ATTENTION; 2]);
        let began = views.began(1);
        assert_eq!(views.titles(1, began, 1000 + GONE + DRAWN), []);
        views.at(1000 + 2 * GONE - 1);
        assert_eq!(views.toasts(), [ATTENTION; 2]);
        views.at(1000 + 2 * GONE);
        assert_eq!(views.toasts(), [None; 2]);
    }

    /// WTOAST-04, TST-07 (Library): the bell of a toast that one view shows
    /// rings in the other too, and in a view that holds its toasts back
    /// before any view shows one, once.
    #[test]
    fn a_bell_rings_in_each_view_that_has_room_and_in_one_that_holds_its_toasts() {
        let mut views = two(Returning::Retake);
        let [alpha, _] = views.viewing();
        views.views.views[0].presence.set(Presence::Glanced);
        let rings = |views: &mut Two| {
            let holders = views.holders;
            holders.map(|holder| views.monitor.bell_for(holder))
        };
        views.needs_attention(&alpha, 1);
        views.at(0);
        assert_eq!(rings(&mut views), [false; 2]);
        let began = views.began(0);
        assert_eq!(views.titles(0, began, DRAWN), [Event::Bell]);
        assert_eq!(rings(&mut views), [true; 2]);
        assert_eq!(rings(&mut views), [false; 2]);
        views.needs_attention(&alpha, 2);
        let holds = views.holders[1];
        views.monitor.holds_for(holds);
        assert_eq!(rings(&mut views), [false, true]);
        views.monitor.holds_for(holds);
        assert_eq!(rings(&mut views), [false; 2]);
    }

    /// A view that lost its room for the shown toast keeps it from no
    /// other; once none has room, it waits.
    #[test]
    fn a_toast_goes_back_once_no_view_has_room() {
        let mut views = two(Returning::Retake);
        let [alpha, _] = views.viewing();
        views.views.views[0].presence.set(Presence::Glanced);
        views.needs_attention(&alpha, 1);
        views.at(0);
        views.toasting(0, Toasting::Requeue, 0);
        assert_eq!(views.toasts(), [ATTENTION; 2]);
        views.toasting(1, Toasting::Requeue, 0);
        assert_eq!(views.toasts(), [None; 2]);
    }

    /// A view that joins is shown nothing raised before; what only a view
    /// that parts was to show goes with it.
    #[test]
    fn a_view_that_joins_or_parts_does_so_for_toasts_at_once() {
        let mut views = two(Returning::Retake);
        let [alpha, _] = views.viewing();
        views.needs_attention(&alpha, 1);
        let late = views.monitor.join(Returning::Retake);
        views.at(0);
        assert_eq!(views.toasts(), [None, ATTENTION]);
        assert!(views.monitor.toast_for(late).is_none());
        views.monitor.part(views.holders[1]);
        assert!(views.monitor.toasts().shown().is_none());
    }

    /// WTOAST-02 (Library): a view that is gone for a while is shown no
    /// toast raised before it is there again, also as the holder it was:
    /// neither the one that showed as it went, which goes on in the other
    /// view, nor one that waited or was raised meanwhile.
    #[test]
    fn a_view_that_lapsed_is_shown_nothing_from_before_its_return() {
        let mut views = two(Returning::Retake);
        let [alpha, beta] = views.viewing();
        let away = views.holders[0];
        views.views.views[0].presence.set(Presence::Glanced);
        views.needs_attention(&alpha, 1);
        views.at(0);
        assert_eq!(views.toasts(), [ATTENTION; 2]);
        views.monitor.lapse(away);
        assert_eq!(views.toasts(), [None, ATTENTION]);
        views.views.views[1].presence.set(Presence::Glanced);
        views.needs_attention(&beta, 1);
        views.monitor.rejoin(away, Returning::Retake);
        assert_eq!(views.monitor.selected_for(away), Some(&alpha));
        views.at(0);
        assert_eq!(views.toasts(), [None, ATTENTION], "still the first");
        views.toasting(1, Toasting::Dismiss, 0);
        views.at(1);
        assert_eq!(views.toasts(), [None, ATTENTION], "and then the second");
        views.needs_attention(&alpha, 2);
        views.toasting(1, Toasting::Dismiss, 1);
        views.at(2);
        assert_eq!(views.toasts(), [ATTENTION; 2], "raised since it is back");
    }

    /// WTOAST-01 (Library): a view whose session another view takes is
    /// still there, and is shown every toast as before.
    #[test]
    fn a_view_whose_session_was_taken_is_shown_toasts_as_before() {
        let mut views = two(Returning::Retake);
        let [alpha, beta] = views.viewing();
        views.monitor.act_for(
            views.holders[1],
            Action::Choose(Choice::Select(alpha.clone())),
            now(),
            &views.views,
        );
        assert_eq!(views.monitor.selected_for(views.holders[0]), Some(&alpha));
        views.needs_attention(&beta, 1);
        views.at(0);
        assert_eq!(views.toasts(), [ATTENTION; 2]);
    }

    /// WTOAST-02 (Library): a monitor that selects nothing by itself shows
    /// its user nothing by itself either: nothing waits for the holder it
    /// starts with.
    #[test]
    fn a_monitor_that_selects_nothing_has_no_view_of_its_own_to_toast_in() {
        let mut views = two(Returning::Retake);
        views.monitor.rejoin(HolderId::SOLE, Returning::Retake);
        views.monitor.selects_nothing();
        let [alpha, beta] = views.viewing();
        for holder in views.holders {
            views.monitor.part(holder);
        }
        views.needs_attention(&alpha, 1);
        views.needs_attention(&beta, 1);
        views.at(0);
        assert_eq!(views.monitor.holders(), [HolderId::SOLE]);
        assert_eq!(views.monitor.toasts().shown(), None);
        assert_eq!(views.monitor.toasts().waiting().count(), 0);
    }
}
