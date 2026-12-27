//! Reading a session without holding it (#1315). A finished or
//! disconnected session needs no control, so every view that selects it
//! may read its history, whoever holds it. One view holds it still, the one
//! that would take it back after a reconnect, and the others read it:
//! nothing they do yields, acquires or resizes it, or reaches it at all.
//!
//! A reader's position is its own and is kept in its record, as how many
//! rows back from the newest it is. Nothing is output to a session that is
//! not connected, so that names the same rows until they are given up: then
//! the reader is at the truncation notice above the oldest row left. The
//! model keeps one position beside, the holder's, which output anchors.
//!
//! As the session's next client opens, the history goes from every reader:
//! each keeps it selected and is shown the take control screen, until its user
//! chooses it or takes control ([`Monitor::show`] decides that). Finished
//! or lost again, it is read again, from its newest row.
use super::*;

impl Monitor {
    /// The session `holder` selected and holds ([`Holder::held`]).
    ///
    /// [`Holder::held`]: super::holder::Holder::held
    pub(super) fn holds(&self, holder: HolderId) -> Option<&SessionAt> {
        self.holders.get(holder)?.held()
    }

    /// Whether `holder` selected `id` and only reads it.
    pub(super) fn reads(&self, holder: HolderId, id: &SessionAt) -> bool {
        self.selected_for(holder) == Some(id) && self.holds(holder).is_none()
    }

    /// Whether `holder` reads `id` already, and may read on.
    pub(super) fn reads_on(&self, holder: HolderId, id: &SessionAt) -> bool {
        self.reads(holder, id) && !self.live(id)
    }

    /// Whether `id` is connected and not known to be final: it can be
    /// controlled, and its history is nobody's to read.
    pub(super) fn live(&self, id: &SessionAt) -> bool {
        self.registry.kind(id) == Some(Kind::Connected)
    }

    /// `holder` reads `id`, from its newest row.
    pub(super) fn read(&mut self, holder: HolderId, id: &SessionAt) {
        if let Some(record) = self.holders.get_mut(holder) {
            record.read(id.clone());
        }
    }

    /// What `holder` reads of the session it selected without holding it,
    /// at its own position: nothing while that is connected.
    pub(super) fn read_by(&self, holder: HolderId) -> Option<vt::View<'_>> {
        let record = self.holders.get(holder)?;
        let (id, back) = record.selected().zip(record.reads())?;
        let view = self.canvas_view(id).filter(|_| !self.live(id))?;
        Some(view.scrolled_to(back))
    }

    /// `session`, which `holder` selected, as its view shows it: a reader's
    /// as it reads it ([`Session::read`]).
    pub(super) fn as_read<'a>(&self, holder: HolderId, session: Session<'a>) -> Session<'a> {
        let record = self.holders.get(holder);
        let reads = record.and_then(|record| Some((record.reads()?, record.taken())));
        let live = self.live(session.id);
        match reads {
            Some((back, taken)) => session.read(live, back, taken),
            None => session,
        }
    }

    /// Scrolls the history of the session `holder` selected by `rows`: a
    /// reader's own position, or the model's for the one that holds it.
    pub(super) fn scroll(&mut self, holder: HolderId, rows: isize) {
        let Some(id) = self.selected_for(holder).cloned() else {
            return;
        };
        if !self.reads(holder, &id) {
            return self.terminal(&id).scroll(rows);
        }
        let to = self.read_by(holder).map(|view| {
            let to = view.scrolled().saturating_add_signed(rows);
            view.scrolled_to(to).scrolled()
        });
        if let Some((record, to)) = self.holders.get_mut(holder).zip(to) {
            record.read_at(&id, to);
        }
    }
}

#[cfg(test)]
mod tests {
    //! Contract tests through the monitor's actions, as a consumer with
    //! three views of different sizes asks them. The sessions have no
    //! client: a test tells what their session daemons say, and reads
    //! what was asked of them.
    use super::super::showing::tests::{LARGE, SMALL, Views, authority, now};
    use super::super::{choosing::tests::*, *};
    use climon2_core::protocol::TerminalSize;
    use climon2_test_home::TempHome;

    /// The truncation notice's place, one above the oldest row.
    const NOTICE: &str = "<notice>";
    const MIDDLE: TerminalSize = TerminalSize { cols: 80, rows: 24 };

    /// A consumer with three views, each a holder; the sole one is gone.
    struct Three {
        monitor: Monitor,
        holders: [HolderId; 3],
        views: Views,
        _home: TempHome,
    }

    /// `row1` to `row<last>`, one per line, the last not ended.
    fn printed(last: usize) -> String {
        let rows: Vec<_> = (1..=last).map(|row| format!("row{row}")).collect();
        rows.join("\r\n")
    }

    /// The text of the row at the top of `view` as far back as it is.
    fn top(view: &vt::View<'_>) -> String {
        let vt::Screen::Normal { rows, history } = view.screen() else {
            return "<alternate>".to_owned();
        };
        let back = view.scrolled();
        if back == 0 {
            return rows.get(0).unwrap().text();
        }
        let at = history.rows.len().checked_sub(back);
        at.map_or(NOTICE.to_owned(), |at| history.rows.get(at).unwrap().text())
    }

    impl Three {
        /// The first view controls Alpha in period 4, which printed 100
        /// rows: 24 on its screen and 76 of history.
        fn with(returning: Returning) -> (Self, SessionAt) {
            let (home, mut monitor) = monitor();
            monitor.part(HolderId::SOLE);
            let holders = [(); 3].map(|()| monitor.join(returning));
            let views = Views::viewed(&holders, &[SMALL, MIDDLE, LARGE]);
            let alpha = discovered(&mut monitor, 1);
            let mut three = Self {
                monitor,
                holders,
                views,
                _home: home,
            };
            three.chooses(0, &alpha);
            three.controls(&alpha, 4, &printed(100));
            three.asked();
            (three, alpha)
        }

        fn act(&mut self, view: usize, action: Action) -> Vec<Event> {
            let holder = self.holders[view];
            self.monitor.act_for(holder, action, now(), &self.views)
        }

        fn chooses(&mut self, view: usize, at: &SessionAt) -> Vec<Event> {
            self.act(view, Action::Choose(Choice::Select(at.clone())))
        }

        fn scrolls(&mut self, view: usize, rows: isize) {
            assert_eq!(self.act(view, Action::Look(Look::Scroll(rows))), []);
        }

        fn selected(&self, view: usize) -> Option<&SessionAt> {
            self.monitor.selected_for(self.holders[view])
        }

        fn asked(&mut self) -> Vec<(SessionAt, Request)> {
            asked(&mut self.monitor)
        }

        fn reports(&mut self, at: &SessionAt, event: ClientEvent) {
            self.monitor.report(at, event, AT, &self.views);
        }

        fn hears(&mut self, at: &SessionAt, presentation: Presentation) {
            self.reports(at, ClientEvent::Presentation(presentation));
        }

        /// `at` is granted in `period` and restored with `text`.
        fn controls(&mut self, at: &SessionAt, period: u64, text: &str) {
            let held = authority(period);
            let geometry = climon2_vt::Geometry::for_host(80, 24).unwrap();
            for presentation in [
                Presentation::Granted(held, geometry),
                Presentation::Answered(Request::Acquire, Ok(())),
                Presentation::Begin(held, geometry),
                Presentation::Display(text.as_bytes().to_vec()),
                Presentation::Complete,
                Presentation::Answered(Request::Ready(held), Ok(())),
            ] {
                self.hears(at, presentation);
            }
            self.frame();
        }

        /// `at`'s connection is lost.
        fn loses(&mut self, at: &SessionAt) {
            self.reports(at, ClientEvent::Ended);
        }

        /// `at`'s command ends, before its connection does.
        fn finishes(&mut self, at: &SessionAt) {
            let known = registry::Final {
                outcome: registry::Outcome::Exit(0),
                changed: Some(AT),
            };
            self.reports(at, ClientEvent::Report(Report::Final(known)));
        }

        fn frame(&mut self) {
            self.monitor.frame(now(), &self.views);
            self.monitor.painted(&self.views);
        }

        /// What `look` makes of the session `view` shows.
        fn session<T>(&self, view: usize, look: impl FnOnce(Session<'_>) -> T) -> Option<T> {
            let rows = self.monitor.rows();
            let session = self.monitor.session_for(self.holders[view], &rows);
            session.map(look)
        }

        /// The top row each view's canvas shows, if it shows content.
        fn tops(&self) -> [Option<String>; 3] {
            [0, 1, 2].map(|view| self.session(view, |at| at.canvas.painted().map(top))?)
        }

        /// The top row of the history each view is offered.
        fn offered(&self) -> [Option<String>; 3] {
            self.holders.map(|holder| {
                let history = self.monitor.history_for(holder, &self.views);
                history.as_ref().map(top)
            })
        }

        /// The three views, the first the holder, read `at`: nothing is
        /// asked of it.
        fn reading(&mut self, at: &SessionAt) {
            for view in [1, 2] {
                assert_eq!(self.chooses(view, at), [Event::Selected]);
                assert_eq!(self.selected(view), Some(at));
            }
            assert_eq!(self.asked(), []);
        }
    }

    fn some<const N: usize>(rows: [&str; N]) -> [Option<String>; N] {
        rows.map(|row| Some(row.to_owned()))
    }

    /// #1315: three views of different sizes read a session at once, after
    /// its connection was lost and after its command ended. Each has a
    /// position of its own, which stops at the oldest row and at the
    /// newest. Whatever a reader does, the session is sent nothing.
    #[test]
    fn three_readers_of_different_sizes_each_have_a_position_of_their_own() {
        for finished in [false, true] {
            let (mut three, alpha) = Three::with(Returning::Retake);
            if finished {
                three.finishes(&alpha);
            } else {
                three.loses(&alpha);
            }
            three.reading(&alpha);
            assert_eq!(three.tops(), some(["row77"; 3]), "finished: {finished}");
            three.scrolls(1, 5);
            three.scrolls(2, 30);
            assert_eq!(three.tops(), some(["row77", "row72", "row47"]));
            three.scrolls(0, 1);
            three.scrolls(1, -2);
            three.scrolls(2, 1000);
            assert_eq!(three.tops(), some(["row76", "row74", "row1"]));
            three.scrolls(1, -1000);
            three.scrolls(2, -1);
            assert_eq!(three.tops(), some(["row76", "row77", "row2"]));
            let holders = if finished { None } else { Some("row76") };
            let offered = [holders, Some("row77"), Some("row2")];
            assert_eq!(three.offered(), offered.map(|row| row.map(str::to_owned)));

            for view in [1, 2] {
                three.act(view, Action::Drive(Drive::Resize));
                three.act(view, Action::Drive(Drive::TakeControl));
                three.act(view, Action::Drive(Drive::Input(b"x".to_vec())));
                three.act(view, Action::Look(Look::Acknowledge));
                let holder = three.holders[view];
                assert!(three.monitor.taking_for(holder, &three.views).is_none());
                assert_eq!(three.monitor.authority_for(holder), None);
                // Chosen again, it is read on from where it was.
                assert_eq!(three.chooses(view, &alpha), [Event::Selected]);
            }
            three.frame();
            assert_eq!(three.tops(), some(["row76", "row77", "row2"]));
            assert_eq!(three.asked(), []);
        }
    }

    /// A covered view is offered no history, whatever the others read.
    #[test]
    fn a_covered_reader_is_offered_no_history() {
        let (mut three, alpha) = Three::with(Returning::Retake);
        three.loses(&alpha);
        three.reading(&alpha);
        three.views.views[1].presence.set(crate::Presence::Covered);
        let row = || Some("row77".to_owned());
        assert_eq!(three.offered(), [row(), None, row()]);
    }

    /// The end of a session its views show as an automatic return, and
    /// that a selection falls to: each reads it.
    #[test]
    fn a_return_and_a_fall_read_a_session_another_view_has() {
        for returning in [Returning::Retake, Returning::TakeControl] {
            let (mut three, alpha) = Three::with(returning);
            let beta = discovered(&mut three.monitor, 2);
            three.chooses(1, &beta);
            three.loses(&alpha);
            three.asked();
            let back = Action::Choose(Choice::Return(alpha.clone()));
            assert_eq!(three.act(2, back), []);
            three.monitor.dismiss(&beta);
            let events = three.monitor.events();
            assert!(matches!(&events[..], [Event::Removed { .. }]), "{events:?}");
            for view in [0, 1, 2] {
                assert_eq!(three.selected(view), Some(&alpha));
            }
            assert_eq!(three.tops(), some(["row77"; 3]));
            assert_eq!(three.asked(), []);
        }
    }

    /// A reader leaves the session it held before, which is yielded, and
    /// leaving one it reads yields nothing. The others read on, the
    /// holder's going included.
    #[test]
    fn a_reader_comes_and_goes_without_the_session_or_the_others() {
        let (mut three, alpha) = Three::with(Returning::Retake);
        let beta = discovered(&mut three.monitor, 2);
        three.chooses(1, &beta);
        granted(&mut three.monitor, &beta, 9);
        three.loses(&alpha);
        three.asked();
        three.chooses(1, &alpha);
        assert_eq!(three.asked(), [(beta.clone(), Request::Yield)]);
        three.chooses(2, &alpha);
        three.scrolls(1, 5);
        three.scrolls(2, 7);
        three.monitor.part(three.holders[2]);
        assert_eq!(three.selected(2), None);
        let row = |row: &str| Some(row.to_owned());
        assert_eq!(three.tops(), [row("row77"), row("row72"), None]);
        three.monitor.part(three.holders[0]);
        assert_eq!(three.tops(), [None, row("row72"), None]);
        assert_eq!(three.asked(), []);
    }

    /// The history goes from every view as the session's next client
    /// opens: only the holder is taken back, a reader is shown the
    /// take control screen and controls nothing, and neither its scrolling nor its
    /// keys reach the session. Lost again, it is read from its newest row.
    #[test]
    fn a_reconnect_takes_the_history_from_every_reader() {
        let (mut three, alpha) = Three::with(Returning::Retake);
        three.loses(&alpha);
        three.reading(&alpha);
        three.scrolls(1, 5);
        opens(&mut three.monitor, &alpha);
        assert_eq!(three.asked(), [(alpha.clone(), Request::Retake(4))]);
        assert_eq!(three.tops(), [None, None, None]);
        assert_eq!(three.offered(), [None, None, None]);

        three.controls(&alpha, 5, &printed(200));
        let sizes: Vec<_> = three
            .asked()
            .into_iter()
            .filter(|(_, asked)| matches!(asked, Request::Resize(..)))
            .collect();
        let resize = Request::Resize(authority(5), SMALL);
        assert_eq!(sizes, [(alpha.clone(), resize)], "its holder's alone");
        three.scrolls(1, 9);
        three.act(1, Action::Drive(Drive::Input(b"x".to_vec())));
        three.act(1, Action::Drive(Drive::Resize));
        assert_eq!(three.asked(), []);
        assert_eq!(three.tops(), [Some("row177".to_owned()), None, None]);
        for view in [1, 2] {
            let shown = three.session(view, |at| {
                let uncontrolled = matches!(at.canvas, crate::Canvas::TakeControlScreen(_));
                (uncontrolled, at.control.to_owned())
            });
            let expected = (true, Control::NotControlling.label().to_owned());
            assert_eq!(shown, Some(expected));
            assert_eq!(three.monitor.authority_for(three.holders[view]), None);
        }
        let back = Action::Choose(Choice::Return(alpha.clone()));
        assert_eq!(three.act(1, back), [], "no choice of its user's");
        assert_eq!(three.selected(1), Some(&alpha), "nothing changed");
        assert_eq!(three.monitor.authority_for(three.holders[1]), None);
        assert_eq!(three.asked(), []);

        three.loses(&alpha);
        assert_eq!(three.tops(), some(["row177"; 3]));
    }

    /// Once nobody holds a session its reader saw reconnect, that reader
    /// takes control of it by a choice or by taking control.
    #[test]
    fn a_reader_takes_control_once_the_session_is_back_and_free() {
        for chosen in [false, true] {
            let (mut three, alpha) = Three::with(Returning::Retake);
            three.loses(&alpha);
            three.reading(&alpha);
            three.monitor.part(three.holders[0]);
            opens(&mut three.monitor, &alpha);
            assert_eq!(three.asked(), [], "nothing is taken by itself");
            if chosen {
                three.chooses(1, &alpha);
            } else {
                three.act(1, Action::Drive(Drive::TakeControl));
            }
            assert_eq!(three.asked(), [(alpha.clone(), Request::Acquire)]);
            three.controls(&alpha, 6, "back");
            let taking = three.monitor.taking_for(three.holders[1], &three.views);
            assert_eq!(taking.unwrap().target, (alpha, authority(6)));
        }
    }

    /// History given up under a reader: one that read the rows that went
    /// is at the notice above the oldest row left, and scrolls from there;
    /// one that read rows still there reads on.
    #[test]
    fn a_reader_of_rows_given_up_is_moved_to_the_notice() {
        let (mut three, alpha) = Three::with(Returning::Retake);
        three.hears(
            &alpha,
            Presentation::Display(format!("\r\n{}", printed(2500)).into()),
        );
        three.loses(&alpha);
        three.reading(&alpha);
        three.scrolls(1, 5);
        three.scrolls(2, 2400);
        assert_eq!(three.tops(), some(["row2477", "row2472", "row77"]));
        three.monitor.memory.history_bytes_total = 0;
        three.monitor.relieve();
        assert_eq!(three.tops(), some(["row2477", "row2472", NOTICE]));
        three.scrolls(2, 3);
        assert_eq!(three.tops()[2].as_deref(), Some(NOTICE));
        three.scrolls(2, -1);
        let vt = three.monitor.canvas_view(&alpha).unwrap();
        let vt::Screen::Normal { history, .. } = vt.screen() else {
            panic!("the normal screen");
        };
        let oldest = history.rows.get(0).unwrap().text();
        assert_eq!(three.tops()[2].as_ref(), Some(&oldest));
    }

    /// LIM-03, #1315: under pressure a session nobody reads gives its
    /// history up before one that is read, whoever holds that one, and
    /// although the unread one was looked at last.
    #[test]
    fn a_session_nobody_reads_gives_up_its_history_first() {
        let (mut three, alpha) = Three::with(Returning::Retake);
        let beta = discovered(&mut three.monitor, 2);
        three.chooses(1, &beta);
        for (at, period) in [(&alpha, 5), (&beta, 9)] {
            three.controls(at, period, &printed(2500));
            three.loses(at);
        }
        three.asked();
        three.reading(&alpha);
        three.monitor.part(three.holders[0]);
        let last = now() + Duration::from_secs(1);
        three.monitor.inspected.insert(beta.clone(), last);
        let held =
            |three: &Three| [&alpha, &beta].map(|at| three.monitor.terminals[at].history_bytes());
        let full = held(&three);
        three.monitor.memory.history_bytes_total = (full[0] + full[1] - 1) as u64;
        three.monitor.relieve();
        let less = held(&three);
        assert_eq!(less[0], full[0]);
        assert!(less[1] < full[1]);
    }

    /// A Delete of a session several views read takes it from each: every
    /// selection falls as the holder's does, the holder's first. That one
    /// holds the session it falls to, so the others only have it selected
    /// (WSEL-11).
    #[test]
    fn a_delete_takes_the_session_from_every_reader() {
        let (mut three, alpha) = Three::with(Returning::Retake);
        let beta = discovered(&mut three.monitor, 2);
        three.monitor.part(three.holders[0]);
        three.loses(&alpha);
        // The holder joined after its reader.
        three.chooses(2, &alpha);
        three.chooses(1, &alpha);
        three.monitor.dismiss(&alpha);
        assert_eq!(three.selected(2), Some(&beta));
        assert_eq!(three.selected(1), Some(&beta));
        assert_eq!(three.monitor.holders.showing(&beta), Some(three.holders[2]));
        let events = three.monitor.events();
        assert!(matches!(&events[..], [Event::Removed { id, .. }] if *id == alpha));
        let acquires = |(_, request): &(SessionAt, Request)| *request == Request::Acquire;
        assert!(!three.asked().iter().any(acquires), "nobody takes it");
    }

    /// The next and the previous session are those beside the one read.
    #[test]
    fn a_neighbour_is_beside_the_session_read() {
        let (mut three, alpha) = Three::with(Returning::Retake);
        discovered(&mut three.monitor, 2);
        discovered(&mut three.monitor, 3);
        three.loses(&alpha);
        three.reading(&alpha);
        let context = crate::command::Context::default();
        let next = |three: &Three, view: usize| {
            let step = crate::command::LibraryCommand::NextSession;
            let holder = three.holders[view];
            three.monitor.command_for(holder, step, &context)
        };
        assert!(next(&three, 0).is_some());
        assert_eq!(next(&three, 1), next(&three, 0));
    }

    /// A view that joined starts at the newest row of a session it comes
    /// to hold, wherever the view that held it before had scrolled. The
    /// one holder a monitor starts with finds it as it left it.
    #[test]
    fn a_view_does_not_take_over_the_position_of_the_one_before() {
        let (mut three, alpha) = Three::with(Returning::Retake);
        three.loses(&alpha);
        three.scrolls(0, 5);
        three.monitor.part(three.holders[0]);
        three.chooses(1, &alpha);
        assert_eq!(three.tops()[1].as_deref(), Some("row77"));

        let (_home, mut monitor) = monitor();
        let (alpha, beta) = (discovered(&mut monitor, 1), discovered(&mut monitor, 2));
        enters(&mut monitor, &alpha);
        let (held, geometry) = (authority(4), climon2_vt::Geometry::for_host(80, 24));
        let geometry = geometry.unwrap();
        for presentation in [
            Presentation::Granted(held, geometry),
            Presentation::Begin(held, geometry),
            Presentation::Display(printed(100).into()),
            Presentation::Complete,
        ] {
            says(&mut monitor, &alpha, presentation);
        }
        monitor.report(&alpha, ClientEvent::Ended, AT, &Viewing);
        let scrolls = Action::Look(Look::Scroll(5));
        monitor.act(scrolls, now(), &Viewing);
        enters(&mut monitor, &beta);
        enters(&mut monitor, &alpha);
        assert_eq!(top(&monitor.history(&Viewing).unwrap()), "row72");
    }

    /// A reader that asks for control of a session its holder does not
    /// control takes it from that holder, with one Take control (#1368):
    /// the holder, which reads it from then on, asks for it back while
    /// that request is under way, and no second one is sent.
    #[test]
    fn a_reader_takes_a_session_its_holder_does_not_control() {
        let (mut three, alpha) = Three::with(Returning::Retake);
        three.loses(&alpha);
        three.reading(&alpha);
        opens(&mut three.monitor, &alpha);
        let declined = climon2_embed::instance::Declined::rejected("taken".to_owned());
        three.hears(
            &alpha,
            Presentation::Answered(Request::Retake(4), Err(declined)),
        );
        three.asked();
        let takes = || Action::Drive(Drive::TakeControl);
        assert_eq!(three.act(1, takes()), []);
        assert_eq!(three.asked(), [(alpha.clone(), Request::Acquire)]);
        assert_eq!(three.act(0, takes()), []);
        assert_eq!(three.asked(), []);
        three.controls(&alpha, 6, "back");
        let taking = three.monitor.taking_for(three.holders[0], &three.views);
        assert_eq!(taking.unwrap().target, (alpha, authority(6)));
        assert_eq!(three.monitor.authority_for(three.holders[1]), None);
    }

    /// An acknowledgement a newer restoration superseded is owed again by
    /// the view that holds the session, whichever others selected it.
    #[test]
    fn a_reader_does_not_answer_for_its_holders_acknowledgement() {
        let (mut three, alpha) = Three::with(Returning::Retake);
        three.monitor.part(three.holders[0]);
        three.loses(&alpha);
        // The reader joined before the holder.
        three.chooses(2, &alpha);
        three.chooses(1, &alpha);
        opens(&mut three.monitor, &alpha);
        three.hears(&alpha, Presentation::Viewable);
        three.chooses(2, &alpha);
        three.controls(&alpha, 5, "back");
        let held = authority(5);
        three.hears(
            &alpha,
            Presentation::Answered(Request::Viewing(held, true), Ok(())),
        );
        three.frame();
        let acknowledged = |three: &mut Three| {
            let asked = three.asked().into_iter().map(|(_, asked)| asked);
            asked
                .filter(|asked| matches!(asked, Request::Acknowledge(_)))
                .count()
        };
        assert_eq!(acknowledged(&mut three), 1, "its choice's");
        three.act(1, Action::Look(Look::Acknowledge));
        three.frame();
        assert_eq!(acknowledged(&mut three), 0, "a reader's is nothing");
        three.act(2, Action::Look(Look::Acknowledge));
        three.frame();
        assert_eq!(acknowledged(&mut three), 1);
        let newer = Authority {
            restoration: 2,
            ..held
        };
        let geometry = climon2_vt::Geometry::for_host(80, 24).unwrap();
        let stale = Err(String::from("stale").into());
        for presentation in [
            Presentation::Begin(newer, geometry),
            Presentation::Complete,
            Presentation::Answered(Request::Acknowledge(held), stale),
            Presentation::Answered(Request::Ready(newer), Ok(())),
        ] {
            three.hears(&alpha, presentation);
        }
        three.frame();
        three.hears(
            &alpha,
            Presentation::Answered(Request::Viewing(newer, true), Ok(())),
        );
        three.frame();
        assert_eq!(acknowledged(&mut three), 1, "owed again");
    }
}
