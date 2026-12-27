//! What waits to be sent, for every subscribed browser (#1422; resolution
//! #1134, item 36): at most [`AT_ONCE`] sends are under way at one time, and
//! one for each browser ([`Lane`]). The one that has waited longest goes
//! next. Nothing here sends anything or reads a clock.
//!
//! There is one lane for each subscription, and for a browser that has none
//! any more only until its send under way is over. So what waits in all is
//! what may wait for one browser, for as many browsers as are paired.
use super::{
    lane::{Ended, Lane, Message},
    outcome::Outcome,
    subscriptions::Subscription,
};
use crate::pairing::Whose;
use std::time::Duration;

/// The most sends that are under way at one time.
pub(crate) const AT_ONCE: usize = 4;

#[derive(Debug, Default)]
pub(super) struct Queue {
    lanes: Vec<Lane>,
}

impl Queue {
    /// `message` is to be sent to `whose`, found at `now`. Why it is not, if
    /// so.
    pub(super) fn takes(
        &mut self,
        whose: &Whose,
        message: Message,
        now: Duration,
    ) -> Result<(), &'static str> {
        if let Some(lane) = self.lane(whose) {
            return lane.takes(message, now);
        }
        let mut lane = Lane::of(whose);
        let taken = lane.takes(message, now);
        self.lanes.push(lane);
        taken
    }

    fn lane(&mut self, whose: &Whose) -> Option<&mut Lane> {
        self.lanes.iter_mut().find(|lane| lane.whose == *whose)
    }

    /// Only the browsers of `subscribed` have notifications from now on.
    pub(super) fn keeps(&mut self, subscribed: &[Subscription]) {
        self.lanes.retain_mut(|lane| {
            let on = subscribed.iter().any(|one| one.whose() == lane.whose);
            if !on {
                lane.is_off();
            }
            on || lane.is_sending()
        });
    }

    /// The web views of the browsers `front` are in front.
    pub(super) fn are_in_front(&mut self, front: &[Whose]) {
        let front = |lane: &&mut Lane| front.contains(&lane.whose);
        self.lanes
            .iter_mut()
            .filter(front)
            .for_each(Lane::is_in_front);
    }

    /// `session` was dealt with, or `viewed` too. The browsers for which
    /// something of it waited, which is sent no more.
    pub(super) fn is_over(&mut self, session: &str, viewed: bool) -> Vec<Whose> {
        let lanes = self.lanes.iter_mut();
        let waited = lanes.filter_map(|lane| {
            let waited = lane.is_over(session, viewed);
            waited.then(|| lane.whose.clone())
        });
        waited.collect()
    }

    /// The one to send now, at `now`, and to whom: it is under way from then
    /// on. None when nothing is due, or as many are under way as may be.
    pub(super) fn next(&mut self, now: Duration) -> Option<(Whose, Message)> {
        let sending = self.lanes.iter().filter(|lane| lane.is_sending());
        if sending.count() >= AT_ONCE {
            return None;
        }
        let lanes = self.lanes.iter_mut();
        let due = lanes.filter_map(|lane| lane.due(now).map(|due| (due, lane)));
        let (due, lane) = due.min_by_key(|(due, _)| *due)?;
        let message = lane.begins(due, now)?;
        Some((lane.whose.clone(), message))
    }

    /// The browsers whose send under way has had its time at `now`, each
    /// once.
    pub(super) fn late(&mut self, now: Duration) -> Vec<Whose> {
        let lanes = self.lanes.iter_mut();
        let late = lanes.filter_map(|lane| lane.is_late(now).then(|| lane.whose.clone()));
        late.collect()
    }

    /// The one that was under way for `whose` is not to be sent after all.
    pub(super) fn withholds(&mut self, whose: &Whose) {
        if let Some(lane) = self.lane(whose) {
            lane.withholds();
        }
    }

    /// The one that was under way for `whose` came to `outcome`, found at
    /// `now`.
    pub(super) fn ends(&mut self, whose: &Whose, outcome: Outcome, now: Duration) -> Option<Ended> {
        self.lane(whose)?.ends(outcome, now)
    }

    /// Whether anything waits for a time to come.
    pub(super) fn is_timed(&self) -> bool {
        self.lanes.iter().any(Lane::is_timed)
    }
}

#[cfg(test)]
mod tests {
    // WPUSH-06 of the web monitor acceptance documents, for all browsers.
    // Each expectation is written from that row and from resolution #1134,
    // item 36.
    use super::*;
    use crate::push::{
        lane::tests::{about, at, whose},
        subscriptions::tests::{entry, listed},
        text::Kind::{Attention, Failed},
    };

    /// To whom the next one goes at `now`, and about which session.
    fn next(queue: &mut Queue, now: Duration) -> Option<(Whose, String)> {
        let (whose, message) = queue.next(now)?;
        Some((whose, message.session.unwrap()))
    }

    fn is(address: &str, session: &str) -> Option<(Whose, String)> {
        Some((whose(address), session.to_owned()))
    }

    /// WPUSH-06 (M36): four sends at most are under way, one for each
    /// browser, and the one that has waited longest goes next. One that ends,
    /// or that is not to be sent after all, leaves its place to the next.
    #[test]
    fn wpush_06_four_sends_at_once_and_one_for_each_browser() {
        let mut queue = Queue::default();
        assert!(!queue.is_timed());
        let names = ["a", "b", "c", "d", "e", "f"];
        for (late, name) in (0_u64..).zip(names) {
            for session in ["1", "2"] {
                let due = at(100 - late);
                queue
                    .takes(&whose(name), about(session, Failed), due)
                    .unwrap();
            }
        }
        assert_eq!(next(&mut queue, at(94)), None, "none is due");
        for name in ["f", "e", "d", "c"] {
            assert_eq!(next(&mut queue, at(200)), is(name, "1"));
        }
        assert_eq!(next(&mut queue, at(200)), None);
        assert!(
            queue
                .ends(&whose("x"), Outcome::Accepted, at(200))
                .is_none()
        );
        assert!(
            queue
                .ends(&whose("e"), Outcome::Accepted, at(200))
                .is_some()
        );
        assert_eq!(next(&mut queue, at(200)), is("e", "2"));
        assert_eq!(next(&mut queue, at(200)), None);
        queue.withholds(&whose("x"));
        assert_eq!(next(&mut queue, at(200)), None);
        queue.withholds(&whose("f"));
        assert_eq!(next(&mut queue, at(200)), is("f", "2"));
    }

    /// WPUSH-06 (M36): each send that has had its 10 seconds is named, once.
    #[test]
    fn wpush_06_the_sends_that_had_their_time_are_named_once() {
        let mut queue = Queue::default();
        for (from, name) in [(0, "a"), (5_000, "b")] {
            queue
                .takes(&whose(name), about("1", Failed), at(from))
                .unwrap();
            assert_eq!(next(&mut queue, at(from)), is(name, "1"));
        }
        assert!(queue.late(at(9_999)).is_empty());
        assert_eq!(queue.late(at(10_000)), [whose("a")]);
        assert_eq!(queue.late(at(15_000)), [whose("b")]);
        assert!(queue.late(at(99_000)).is_empty());
        assert!(queue.is_timed());
    }

    /// WPUSH-05, WPUSH-06: what is over is over for every browser, and those
    /// for which it waited are named. A web view in front counts for its own
    /// browser alone.
    #[test]
    fn wpush_05_each_browser_has_a_count_of_its_own() {
        let mut queue = Queue::default();
        for name in ["a", "b"] {
            for session in ["1", "2", "3", "4", "5"] {
                queue
                    .takes(&whose(name), about(session, Attention), at(0))
                    .unwrap();
                queue.next(at(0)).unwrap();
                queue.ends(&whose(name), Outcome::Accepted, at(0));
            }
        }
        queue.are_in_front(&[whose("b")]);
        let refused = queue.takes(&whose("a"), about("6", Attention), at(0));
        assert_eq!(refused, Err("too many in a minute"));
        assert_eq!(
            queue.takes(&whose("b"), about("6", Attention), at(0)),
            Ok(())
        );
        assert_eq!(queue.is_over("6", true), [whose("b")]);
        assert!(queue.is_over("6", true).is_empty());
    }

    /// A browser that has no subscription any more keeps its place only until
    /// its send is over, and then nothing is held for it.
    #[test]
    fn a_browser_without_a_subscription_is_kept_only_while_a_send_is_under_way() {
        let mut queue = Queue::default();
        let here = listed(&[entry("here")]);
        for name in ["here", "gone", "sending"] {
            queue
                .takes(&whose(name), about("1", Failed), at(0))
                .unwrap();
        }
        queue.next(at(0)).unwrap();
        queue.next(at(0)).unwrap();
        queue.next(at(0)).unwrap();
        for name in ["here", "gone"] {
            queue.ends(&whose(name), Outcome::Accepted, at(0));
        }
        queue.keeps(&here);
        assert_eq!(queue.lanes.len(), 2);
        let ended = queue.ends(&whose("sending"), Outcome::Unreachable, at(0));
        assert_eq!(ended.unwrap().again, None);
        assert!(!queue.is_timed());
        queue.keeps(&here);
        assert_eq!(queue.lanes.len(), 1);
    }
}
