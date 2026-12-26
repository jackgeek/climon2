//! In which views the bell of a toast rings (#1401; #1137, "Toasts and the
//! bell"), for a consumer with several views:
//!
//! - in each view that has room for the toast, as the first of them shows
//!   it in full;
//! - in a view that keeps its toasts back, as in Snapshot mode, as soon as
//!   the toast waits for it (toasts.md, "Behind dialogs and in Snapshot
//!   mode");
//! - in no view twice, however often the toast goes back to the queue, and
//!   in none that had no room for it then: no bell is made up later.
//!
//! Whether anything is heard is the consumer's to say. A consumer with one
//! view hears of its bell as `Event::Bell` ([`Toasts::titled`]).
use super::*;

impl Shown {
    /// A view shows it in full, the first to do so: the views its bell
    /// rings in now. It rings in no other later.
    pub(super) fn first_shown(&mut self) -> Views {
        let rang = std::mem::replace(&mut self.rang, self.views.clone());
        if !self.content.kind.rings() {
            return Views::new();
        }
        let with_room = &self.views - &self.roomless;
        &with_room - &rang
    }
}

impl Toasts {
    /// `view` keeps back every toast that is for it: the bell of each that
    /// rings one rings there now, unless it did.
    pub(crate) fn held_in(&mut self, view: HolderId) {
        let shown = self.shown.iter_mut();
        let shown = shown.map(|shown| (shown.content.kind, &shown.views, &mut shown.rang));
        let waiting = self.waiting.iter_mut();
        let waiting = waiting.map(|queued| (queued.toast.kind, &queued.views, &mut queued.rang));
        for (kind, views, rang) in shown.chain(waiting) {
            if kind.rings() && views.contains(&view) && rang.insert(view) {
                self.bells.insert(view);
            }
        }
    }

    /// Whether a bell is to ring in `view` that was not asked for yet.
    pub(crate) fn bell_in(&mut self, view: HolderId) -> bool {
        self.bells.remove(&view)
    }
}

#[cfg(test)]
mod tests {
    //! WTOAST-04 and TST-07 in the crate, on a clock the tests move, at the
    //! web monitor's timings: a toast shows at once, for three seconds.
    //! Each expectation is written from #1137, "Toasts and the bell", and
    //! toasts.md, "Behind dialogs and in Snapshot mode".
    use super::super::timing::tests::ms;
    use super::*;

    const WEB: Timings = Timings {
        border: Duration::ZERO,
        hold: Duration::from_secs(3),
        fade: Duration::ZERO,
    };

    fn id(last: u8) -> SessionAt {
        let id = format!("00000000-0000-4000-8000-0000000000{last:02x}");
        SessionAt::local(id.parse().unwrap())
    }

    /// Three views, which of them have room for a toast, and now.
    struct Three {
        toasts: Toasts,
        room: [bool; 3],
        now: Instant,
    }

    const VIEWS: [HolderId; 3] = [HolderId(1), HolderId(2), HolderId(3)];

    impl Three {
        fn new() -> Self {
            let mut toasts = Toasts::new(WEB);
            toasts.part(HolderId::SOLE);
            for view in VIEWS {
                toasts.join(view);
            }
            Self {
                toasts,
                room: [true; 3],
                now: climon2_platform::clock::epoch(),
            }
        }

        fn frame(&mut self) {
            let room = self.room;
            let fits = |view, _: &Toast| room[VIEWS.iter().position(|each| *each == view).unwrap()];
            self.toasts.advance_in(self.now, fits);
        }

        fn news(&mut self, session: u8, news: News) {
            let label = format!("{session}");
            self.toasts.announced(&id(session), news, label, None);
        }

        /// The view `view` shows the toast in full.
        fn shows(&mut self, view: usize) {
            let (began, _) = self.toasts.shown_in(VIEWS[view]).unwrap();
            self.toasts.titled_in(VIEWS[view], began, self.now);
        }

        fn holds(&mut self, view: usize) {
            self.toasts.held_in(VIEWS[view]);
        }

        /// The views whose bell is to ring.
        fn rings(&mut self) -> Vec<usize> {
            let rung = (0..3).filter(|view| self.toasts.bell_in(VIEWS[*view]));
            rung.collect()
        }
    }

    /// WTOAST-04, WTOAST-03: a bell rings once in each view that has room
    /// for the toast, as the first of them shows it in full. It rings in
    /// none that had no room then, though the toast shows there later, and
    /// in none when the toast is back after an announcement.
    #[test]
    fn wtoast_04_a_bell_rings_once_in_each_view_with_room_and_never_later() {
        let mut three = Three::new();
        three.room = [true, true, false];
        three.news(1, News::Attention(1));
        three.frame();
        assert_eq!(three.rings(), [0; 0], "nobody has shown it yet");
        three.shows(1);
        assert_eq!(three.rings(), [0, 1]);
        assert_eq!(three.rings(), [0; 0], "once");
        three.shows(0);
        three.shows(2);
        assert_eq!(three.rings(), [0; 0], "no bell is made up later");

        three.now += ms(1000);
        let paired = "Paired".to_owned();
        three.toasts.announcement(&VIEWS, paired);
        three.room = [true; 3];
        three.frame();
        (0..3).for_each(|view| three.shows(view));
        assert_eq!(three.rings(), [0; 0], "an announcement rings none");
        three.now += ms(3000);
        three.frame();
        assert_eq!(three.toasts.shown().unwrap().label, "1", "it is back");
        three.shows(2);
        assert_eq!(three.rings(), [0; 0]);
    }

    /// WTOAST-04, TST-07: attention and each outcome ring, and nothing else
    /// does, shown or held back.
    #[test]
    fn wtoast_04_only_attention_and_an_outcome_ring() {
        for held in [false, true] {
            let mut three = Three::new();
            let news = [
                News::Attention(1),
                News::Final { succeeded: true },
                News::Final { succeeded: false },
            ];
            for news in news {
                three.news(1, news);
                three.frame();
                if held {
                    three.holds(0);
                } else {
                    three.shows(0);
                }
                let rung = if held { vec![0] } else { vec![0, 1, 2] };
                assert_eq!(three.rings(), rung, "{news:?}");
                three.toasts.dismiss(three.now);
                three.frame();
            }
            three.toasts.notice(Kind::Notice, "Bell on".to_owned());
            three.frame();
            if held {
                three.holds(0);
            } else {
                three.shows(0);
            }
            assert_eq!(three.rings(), [0; 0]);
        }
    }

    /// TST-07: in a view that holds its toasts back each one that waits for
    /// it rings, the one that shows elsewhere too, once, and not again when
    /// it shows there. The other views ring as ever. A toast that is not
    /// for the view rings there never.
    #[test]
    fn tst_07_a_view_that_holds_its_toasts_rings_for_each_once() {
        let mut three = Three::new();
        three.room = [false, true, true];
        three.news(1, News::Attention(1));
        three.frame();
        three.holds(0);
        assert_eq!(three.rings(), [0]);
        three.holds(0);
        assert_eq!(three.rings(), [0; 0], "it rang for that one");
        three.shows(1);
        assert_eq!(three.rings(), [1, 2]);
        // One waits behind the toast that shows elsewhere.
        three.news(2, News::Attention(1));
        three.holds(0);
        assert_eq!(three.rings(), [0]);
        // One that it viewed is not for it.
        let viewed = Some(VIEWS[0]);
        let news = News::Attention(1);
        three.toasts.announced(&id(3), news, "3".to_owned(), viewed);
        three.holds(0);
        assert_eq!(three.rings(), [0; 0]);

        three.room = [true; 3];
        three.toasts.dismiss(three.now);
        three.now += ms(1);
        three.frame();
        assert_eq!(three.toasts.shown().unwrap().label, "2");
        three.shows(0);
        assert_eq!(
            three.rings(),
            [1, 2],
            "it rang in the first when it was held"
        );
    }

    /// A view that parted has no bell, and one that comes later is told of
    /// none from before.
    #[test]
    fn wtoast_04_a_view_that_is_gone_has_no_bell() {
        let mut three = Three::new();
        three.news(1, News::Attention(1));
        three.frame();
        three.shows(0);
        three.toasts.part(VIEWS[1]);
        three.toasts.join(VIEWS[1]);
        assert_eq!(three.rings(), [0, 2]);
    }
}
