//! What one paired browser is sent, one after the other (#1422; resolution
//! #1134, items 33 to 36). Nothing here sends anything or reads a clock.
//!
//! - **A burst.** At most [`MOST`] events are sent in any [`WINDOW`]. What
//!   comes after them is not sent; one notification says that more occurred,
//!   at most once in the same time. An event counts from when it was last
//!   handed to the push service, and while it waits. One that the push
//!   service did not take counts no more. The count starts again when a web
//!   view of the browser is in front.
//! - **A repeat.** Attention is not sent again of a session whose last
//!   notification here said so, until the session was viewed.
//! - **The test notification, the one of a pairing and the warning of a
//!   pairing's end** are held back by neither, and count as none (THR-05).
//! - **Another try.** A send that did not reach the push service, or that it
//!   asked to wait with, is tried again after each of [`AGAIN`], unless its
//!   session was dealt with, or something newer of it waits.
//! - **One at a time.** A session's newer notification takes the place of the
//!   older one on the device, so the order counts, and a push service that
//!   does not answer costs this browser's place alone. What waits for
//!   another try holds nothing back.
//!
//! What waits is bounded by the burst: [`MOST`] events, and one of each of
//! those that are about no session: the one that says more occurred, the
//! test notification, the one of a pairing and the warning of a pairing's
//! end. So browsers that are paired while the one of a pairing still waits
//! are told by that one.
use super::{https::LIMIT, news::Event, outcome::Outcome, text::Kind};
use crate::pairing::Whose;
use std::{collections::BTreeSet, time::Duration};

/// The most events that one browser is sent in any [`WINDOW`].
pub(crate) const MOST: usize = 5;
pub(crate) const WINDOW: Duration = Duration::from_secs(60);
/// How long after each failure a send is tried again.
pub(crate) const AGAIN: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(30)];

/// The most that waits for one browser: its events, and one of each of the
/// four that are about no session.
pub(crate) const WAITING_MOST: usize = MOST + 4;

/// Why an event is not sent: as many were as may be.
const TOO_MANY: &str = "too many in a minute";
/// Why an event is not sent: the browser was told of it, and nobody has
/// viewed its session since.
const REPEATED: &str = "told already";

/// What a notification says.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Message {
    pub(super) kind: Kind,
    /// The session reference of the session it is about, if it is about one.
    pub(super) session: Option<String>,
    pub(super) label: String,
}

impl Message {
    /// The one that tells of `event`.
    pub(super) fn of(event: &Event) -> Self {
        Self {
            kind: event.kind,
            session: Some(event.session.clone()),
            label: event.label.clone(),
        }
    }

    /// The one of `kind` that is about no session.
    pub(super) fn alone(kind: Kind) -> Self {
        Self {
            kind,
            session: None,
            label: String::new(),
        }
    }

    /// Whether it takes the place of `other`: both are about one session, or
    /// both are the same notification about none.
    fn replaces(&self, other: &Self) -> bool {
        // A warning says what is left of a pairing: the newer one is right.
        let same = || self.kind.word() == other.kind.word();
        self.session == other.session && (self.session.is_some() || same())
    }

    fn is_about(&self, session: &str) -> bool {
        self.session.as_deref() == Some(session)
    }
}

/// One that is to be sent at `due`, or as soon after as there is a place.
#[derive(Debug)]
struct Waiting {
    message: Message,
    /// How often it was tried.
    tried: usize,
    due: Duration,
}

/// The one that is under way.
#[derive(Debug)]
struct Sending {
    message: Message,
    tried: usize,
    since: Duration,
    /// It had its time, and is being given up.
    cut: bool,
    /// Its session was dealt with meanwhile: it is not tried again.
    over: bool,
    /// Its session was viewed meanwhile.
    viewed: bool,
}

/// What a send that is over was, and what follows.
#[derive(Debug)]
pub(super) struct Ended {
    pub(super) message: Message,
    pub(super) outcome: Outcome,
    /// How long from now it is tried again, if it is.
    pub(super) again: Option<Duration>,
}

/// What is sent to one paired browser.
#[derive(Debug)]
pub(super) struct Lane {
    pub(super) whose: Whose,
    waiting: Vec<Waiting>,
    sending: Option<Sending>,
    /// When each event of the last [`WINDOW`] was handed over.
    sent: Vec<Duration>,
    /// When the last one that says more occurred was.
    more: Option<Duration>,
    /// The sessions whose last notification said that they need attention,
    /// and which nobody has viewed since.
    told: BTreeSet<String>,
}

impl Lane {
    pub(super) fn of(whose: &Whose) -> Self {
        Self {
            whose: whose.clone(),
            waiting: Vec::new(),
            sending: None,
            sent: Vec::new(),
            more: None,
            told: BTreeSet::new(),
        }
    }

    /// `message` is to be sent, found at `now`. Why it is not, if so.
    pub(super) fn takes(&mut self, message: Message, now: Duration) -> Result<(), &'static str> {
        let event = message.session.is_some();
        if event && self.repeats(&message) {
            return Err(REPEATED);
        }
        self.waiting
            .retain(|waiting| !message.replaces(&waiting.message));
        if event && self.counted(now) >= MOST {
            self.says_more(now);
            return Err(TOO_MANY);
        }
        self.waits(message, 0, now);
        Ok(())
    }

    fn waits(&mut self, message: Message, tried: usize, due: Duration) {
        self.waiting.push(Waiting {
            message,
            tried,
            due,
        });
    }

    /// Whether `message` says again what its session's last one said.
    fn repeats(&self, message: &Message) -> bool {
        let told = message.session.as_ref();
        message.kind == Kind::Attention && told.is_some_and(|told| self.told.contains(told))
    }

    /// The notifications that wait or are under way.
    fn pending(&self) -> impl Iterator<Item = &Message> {
        let sending = self.sending.iter().map(|sending| &sending.message);
        self.waiting
            .iter()
            .map(|waiting| &waiting.message)
            .chain(sending)
    }

    /// How many events count at `now` towards the most there may be.
    fn counted(&mut self, now: Duration) -> usize {
        self.sent.retain(|sent| counts(*sent, now));
        let events = self.pending().filter(|message| message.session.is_some());
        self.sent.len() + events.count()
    }

    /// More occurred than is sent: one notification says so, unless one did.
    fn says_more(&mut self, now: Duration) {
        let more = Message::alone(Kind::More);
        let said = self.more.is_some_and(|said| counts(said, now));
        if !said && !self.pending().any(|pending| *pending == more) {
            self.waits(more, 0, now);
        }
    }

    /// A web view of the browser is in front: the count starts again.
    pub(super) fn is_in_front(&mut self) {
        self.sent.clear();
        self.more = None;
    }

    /// When the next one is due that can be sent by `now`. None while one is
    /// under way.
    pub(super) fn due(&self, now: Duration) -> Option<Duration> {
        let waiting = self.waiting.iter().filter(|_| self.sending.is_none());
        waiting.map(|one| one.due).filter(|due| *due <= now).min()
    }

    /// The one that was due at `due` is under way from `now` on.
    pub(super) fn begins(&mut self, due: Duration, now: Duration) -> Option<Message> {
        let place = self.waiting.iter().position(|one| one.due == due)?;
        let Waiting { message, tried, .. } = self.waiting.remove(place);
        self.sending = Some(Sending {
            message: message.clone(),
            tried,
            since: now,
            cut: false,
            over: false,
            viewed: false,
        });
        Some(message)
    }

    pub(super) fn is_sending(&self) -> bool {
        self.sending.is_some()
    }

    /// Whether anything waits for a time to come.
    pub(super) fn is_timed(&self) -> bool {
        self.sending.is_some() || !self.waiting.is_empty()
    }

    /// Whether the one that is under way has had its time at `now`, said
    /// once.
    pub(super) fn is_late(&mut self, now: Duration) -> bool {
        let sending = self.sending.as_mut().filter(|sending| !sending.cut);
        let late = sending.filter(|sending| sending.since.saturating_add(LIMIT) <= now);
        late.map(|sending| sending.cut = true).is_some()
    }

    /// The one that was under way is not to be sent after all.
    pub(super) fn withholds(&mut self) {
        self.sending = None;
    }

    /// The one that was under way came to `outcome`, found at `now`.
    pub(super) fn ends(&mut self, outcome: Outcome, now: Duration) -> Option<Ended> {
        let sending = self.sending.take()?;
        let outcome = outcome.of_a_cut(sending.cut);
        if outcome.may_have_arrived() {
            self.counts(&sending);
        }
        if matches!(outcome, Outcome::Accepted) {
            self.tells(&sending);
        }
        let again = self.again(&sending, &outcome);
        if let Some(again) = again {
            let message = sending.message.clone();
            self.waits(message, sending.tried + 1, now.saturating_add(again));
        }
        Some(Ended {
            message: sending.message,
            outcome,
            again,
        })
    }

    /// `sent` counts from when it was handed over.
    fn counts(&mut self, sent: &Sending) {
        match sent.message.kind {
            Kind::Test | Kind::Paired | Kind::Expiry(_) => {}
            Kind::More => self.more = Some(sent.since),
            Kind::Attention | Kind::Succeeded | Kind::Failed => self.sent.push(sent.since),
        }
    }

    /// The browser was told what `sent` says.
    fn tells(&mut self, sent: &Sending) {
        let Some(session) = &sent.message.session else {
            return;
        };
        if sent.message.kind == Kind::Attention && !sent.viewed {
            self.told.insert(session.clone());
        } else {
            self.told.remove(session);
        }
    }

    /// How long until `sent`, which came to `outcome`, is tried again, if it
    /// is.
    fn again(&self, sent: &Sending, outcome: &Outcome) -> Option<Duration> {
        let newer = self.waiting.iter();
        let newer = newer.map(|waiting| &waiting.message);
        let replaced = newer.into_iter().any(|newer| newer.replaces(&sent.message));
        let wanted = outcome.may_be_tried_again() && !sent.over && !replaced;
        AGAIN.get(sent.tried).copied().filter(|_| wanted)
    }

    /// `session` was dealt with, or `viewed` too: nothing of it is sent any
    /// more that waits, or tried again. One that was viewed can say again
    /// that it needs attention. Whether anything waited.
    pub(super) fn is_over(&mut self, session: &str, viewed: bool) -> bool {
        let before = self.waiting.len();
        self.waiting
            .retain(|waiting| !waiting.message.is_about(session));
        let sending = self.sending.as_mut();
        if let Some(sending) = sending.filter(|sending| sending.message.is_about(session)) {
            sending.over = true;
            sending.viewed |= viewed;
        }
        if viewed {
            self.told.remove(session);
        }
        self.waiting.len() < before
    }

    /// Its browser has no notifications any more: nothing waits, and nothing
    /// is remembered. What is under way is not tried again.
    pub(super) fn is_off(&mut self) {
        let sending = self.sending.take();
        *self = Self::of(&self.whose);
        self.sending = sending.map(|sending| Sending {
            over: true,
            viewed: true,
            ..sending
        });
    }
}

/// Whether what was sent at `sent` still counts at `now`.
fn counts(sent: Duration, now: Duration) -> bool {
    sent.saturating_add(WINDOW) > now
}

#[cfg(test)]
pub(super) mod tests {
    // WPUSH-05 and WPUSH-06 of the web monitor acceptance documents, for one
    // browser. Each expectation is written from those rows and from
    // resolution #1134, items 33 to 36.
    use super::*;
    use crate::{
        browsers::DaysLeft::{Hours, ThreeDays},
        key::PublicKey,
    };
    use Kind::{Attention, Expiry, Failed, More, Paired, Succeeded, Test};
    use Outcome::{Accepted, AskedToWait, Gone, Refused, TooSlow, Unreachable};

    pub(in crate::push) fn at(millis: u64) -> Duration {
        Duration::from_secs(1000) + Duration::from_millis(millis)
    }

    pub(in crate::push) fn whose(address: &str) -> Whose {
        Whose::of(PublicKey::nobody(), address)
    }

    pub(in crate::push) fn about(session: &str, kind: Kind) -> Message {
        Message::of(&Event {
            session: session.to_owned(),
            kind,
            label: format!("label of {session}"),
        })
    }

    fn lane() -> Lane {
        Lane::of(&whose("phone"))
    }

    impl Lane {
        /// The next one goes at `now`: what it says, if one is due.
        fn goes(&mut self, now: Duration) -> Option<Message> {
            let due = self.due(now)?;
            self.begins(due, now)
        }

        /// The next one goes at `now` and comes to `outcome` at once.
        fn sends(&mut self, now: Duration, outcome: Outcome) -> (Message, Option<Duration>) {
            let message = self.goes(now).expect("one is due");
            let ended = self.ends(outcome, now).expect("it was under way");
            assert_eq!(ended.message, message);
            (message, ended.again)
        }

        /// `message` is taken at `now`, and is what goes next, and is accepted.
        fn told(&mut self, message: &Message, now: Duration) {
            assert_eq!(self.takes(message.clone(), now), Ok(()));
            assert_eq!(self.sends(now, Accepted), (message.clone(), None));
        }

        fn is_idle(&self, now: Duration) -> bool {
            self.due(now).is_none()
        }
    }

    const TOLD: Result<(), &str> = Err("told already");
    const MANY: Result<(), &str> = Err("too many in a minute");

    /// WPUSH-05 (M33): five events in any 60 seconds, then one that says more
    /// occurred, and then none until the first of the five is a minute old.
    /// The time counts from when each was sent, to the millisecond.
    #[test]
    fn wpush_05_five_events_a_minute_then_one_that_says_more_then_none() {
        let mut lane = lane();
        for (sent, session) in ["a", "b", "c", "d", "e"].into_iter().enumerate() {
            lane.told(&about(session, Failed), at(sent as u64 * 1000));
        }
        assert_eq!(lane.takes(about("f", Failed), at(5_000)), MANY);
        let more = Message::alone(More);
        let (said, again) = lane.sends(at(5_000), Unreachable);
        assert_eq!((said, again), (more.clone(), Some(AGAIN[0])));
        assert_eq!(lane.sends(at(10_000), Accepted), (more.clone(), None));
        assert_eq!(lane.takes(about("g", Attention), at(59_999)), MANY);
        assert!(lane.is_idle(at(59_999)));
        // The first is a minute old: one more, and no more than one.
        lane.told(&about("h", Failed), at(60_000));
        assert_eq!(lane.takes(about("i", Failed), at(60_000)), MANY);
        assert!(lane.is_idle(at(60_000)), "said less than a minute ago");
        lane.told(&about("j", Failed), at(61_000));
        lane.told(&about("k", Failed), at(62_000));
        lane.told(&about("l", Failed), at(63_000));
        lane.told(&about("m", Failed), at(64_000));
        assert_eq!(lane.takes(about("n", Failed), at(69_999)), MANY);
        assert!(lane.is_idle(at(69_999)));
        assert_eq!(lane.takes(about("o", Failed), at(70_000)), MANY);
        assert_eq!(lane.sends(at(70_000), Accepted), (more, None));
    }

    /// WPUSH-05 (M33): what waits and what is under way counts too, so no
    /// more than five events and one of each of the four that are about no
    /// session ever wait, however many events and pairings there are.
    #[test]
    fn wpush_05_what_waits_is_bounded() {
        let mut lane = lane();
        assert_eq!(lane.takes(about("0", Failed), at(0)), Ok(()));
        assert_eq!(lane.goes(at(0)), Some(about("0", Failed)));
        let taken = (1..100).filter(|event| {
            let event = about(&event.to_string(), Failed);
            for alone in [Test, Paired, Expiry(ThreeDays), Expiry(Hours)] {
                assert_eq!(lane.takes(Message::alone(alone), at(1)), Ok(()));
            }
            lane.takes(event, at(1)).is_ok()
        });
        assert_eq!(taken.count(), 4);
        assert_eq!(lane.waiting.len(), 8);
        assert_eq!(lane.ends(Refused, at(2)).unwrap().again, None);
        // One that was refused was not sent, and counts no more.
        assert_eq!(lane.takes(about("a", Failed), at(3)), Ok(()));
        assert_eq!(lane.takes(about("b", Failed), at(3)), MANY);
        assert_eq!(lane.waiting.len(), WAITING_MOST);
        // While the one that says more occurred is under way it is enough.
        while lane.goes(at(4)).unwrap().kind != More {
            lane.ends(Accepted, at(4));
        }
        assert_eq!(lane.takes(about("c", Failed), at(5)), MANY);
        assert!(!lane.waiting.iter().any(|one| one.message.kind == More));
    }

    /// WPUSH-05 (M35): the test notification is held back by nothing, counts
    /// as no event, and replaces only one of its own that waits.
    #[test]
    fn wpush_05_the_test_notification_is_never_held_back() {
        let mut lane = lane();
        let test = Message::alone(Test);
        (0..9).for_each(|_| lane.told(&test, at(0)));
        for session in ["a", "b", "c", "d", "e"] {
            lane.told(&about(session, Failed), at(0));
        }
        assert_eq!(lane.takes(about("f", Failed), at(0)), MANY);
        lane.sends(at(0), Accepted);
        lane.told(&test, at(0));
        assert_eq!(lane.takes(test.clone(), at(0)), Ok(()));
        assert_eq!(lane.takes(test.clone(), at(0)), Ok(()));
        assert_eq!(lane.sends(at(0), Accepted), (test, None));
        assert!(lane.is_idle(at(0)));
    }

    /// WPUSH-05 (M35, THR-05): the notification of a pairing and the warning
    /// of a pairing's end are held back by nothing, count as no event, and
    /// each replaces only one of its own that waits.
    #[test]
    fn wpush_05_a_pairing_and_the_expiry_warning_are_never_held_back() {
        let mut lane = lane();
        for session in ["a", "b", "c", "d", "e"] {
            lane.told(&about(session, Failed), at(0));
        }
        assert_eq!(lane.takes(about("f", Failed), at(0)), MANY);
        lane.sends(at(0), Accepted);
        let alone = [Paired, Expiry(ThreeDays)].map(Message::alone);
        for alone in &alone {
            (0..9).for_each(|_| lane.told(alone, at(0)));
        }
        for alone in &alone {
            assert_eq!(lane.takes(alone.clone(), at(0)), Ok(()));
            assert_eq!(lane.takes(alone.clone(), at(0)), Ok(()));
        }
        assert_eq!(lane.waiting.len(), 2, "one of each waits");
        assert_eq!(lane.sends(at(0), Accepted).0.kind, Paired);
        assert_eq!(lane.sends(at(0), Accepted).0.kind, Expiry(ThreeDays));
        assert!(lane.is_idle(at(0)));
        // None of them counted: when the five are a minute old, five more go.
        assert_eq!(lane.takes(about("g", Failed), at(59_999)), MANY);
        for session in ["h", "i", "j", "k", "l"] {
            lane.told(&about(session, Failed), at(60_000));
        }
        assert_eq!(lane.takes(about("m", Failed), at(60_000)), MANY);
    }

    /// WPUSH-05 (M33): a web view of the browser in front starts the count
    /// again, for the events and for the one that says more occurred.
    #[test]
    fn wpush_05_a_web_view_in_front_starts_the_count_again() {
        let mut lane = lane();
        for round in ["1", "2"] {
            for session in ["a", "b", "c", "d", "e"] {
                lane.told(&about(&format!("{session}{round}"), Failed), at(0));
            }
            assert_eq!(lane.takes(about("f", Failed), at(0)), MANY);
            assert_eq!(lane.sends(at(0), Accepted).0, Message::alone(More));
            lane.is_in_front();
        }
    }

    /// WPUSH-05 (M34): attention is not sent again while the last that the
    /// browser was sent of the session said so and nobody viewed it since.
    /// Another session's is, and an outcome always is.
    #[test]
    fn wpush_05_attention_is_not_repeated_until_the_session_was_viewed() {
        let mut lane = lane();
        let attention = about("a", Attention);
        lane.told(&attention, at(0));
        // It was dealt with, and not viewed.
        assert!(!lane.is_over("a", false));
        assert_eq!(lane.takes(attention.clone(), at(100_000)), TOLD);
        lane.told(&about("b", Attention), at(100_000));
        assert!(!lane.is_over("a", true));
        lane.told(&attention, at(100_000));
        assert_eq!(lane.takes(attention.clone(), at(200_000)), TOLD);
        lane.told(&about("a", Succeeded), at(200_000));
        lane.told(&about("a", Failed), at(200_000));
        // The last one said that it ended, so this one is no repeat.
        lane.told(&attention, at(200_000));

        // What the browser did not get, it was not told.
        for outcome in [Refused, TooSlow, Gone] {
            lane.is_over("a", true);
            lane.takes(attention.clone(), at(300_000)).unwrap();
            lane.sends(at(300_000), outcome);
            lane.is_in_front();
            lane.told(&attention, at(300_000));
        }

        // Viewed while it was under way.
        lane.is_over("a", true);
        lane.takes(attention.clone(), at(400_000)).unwrap();
        lane.goes(at(400_000));
        lane.is_over("a", true);
        lane.is_over("a", false);
        lane.ends(Accepted, at(400_000));
        lane.told(&attention, at(400_000));
    }

    /// WPUSH-06 (M36): two retries, 5 seconds after the first failure and 30
    /// after the second, and only when the push service is out of reach or
    /// asks to wait.
    #[test]
    fn wpush_06_two_retries_after_5_and_30_seconds_in_two_cases_alone() {
        let outcomes: [fn() -> Outcome; 2] = [|| Unreachable, || AskedToWait];
        for outcome in outcomes {
            let mut lane = lane();
            let message = about("a", Failed);
            lane.takes(message.clone(), at(0)).unwrap();
            let after = |seconds| (message.clone(), Some(Duration::from_secs(seconds)));
            assert_eq!(lane.sends(at(0), outcome()), after(5));
            assert!(lane.is_timed());
            assert!(lane.is_idle(at(4_999)));
            assert_eq!(lane.sends(at(5_000), outcome()), after(30));
            assert!(lane.is_idle(at(34_999)));
            assert_eq!(lane.sends(at(36_000), outcome()), (message, None));
            assert!(!lane.is_timed());
            assert_eq!(lane.counted(at(36_000)), 0, "none was taken");
        }
        for outcome in [Accepted, Gone, Refused, TooSlow] {
            let mut lane = lane();
            lane.takes(about("a", Failed), at(0)).unwrap();
            assert_eq!(lane.sends(at(0), outcome).1, None);
            assert!(!lane.is_timed());
        }
        let mut lane = lane();
        lane.takes(Message::alone(Test), at(0)).unwrap();
        assert!(lane.sends(at(0), Unreachable).1.is_some());
    }

    /// What waits for another try holds nothing back, and one that fails is
    /// tried again after its own time.
    #[test]
    fn what_waits_for_another_try_holds_nothing_back() {
        let mut lane = lane();
        lane.takes(about("a", Failed), at(0)).unwrap();
        lane.sends(at(0), Unreachable);
        lane.takes(about("b", Failed), at(1_000)).unwrap();
        lane.takes(about("c", Failed), at(1_000)).unwrap();
        assert_eq!(lane.sends(at(6_000), Accepted).0, about("b", Failed));
        assert_eq!(lane.sends(at(6_000), Accepted).0, about("c", Failed));
        assert_eq!(lane.sends(at(6_000), Accepted).0, about("a", Failed));
    }

    /// WPUSH-06 (M36): an event that is over is not sent, whether it waits
    /// for its first try or another, or is under way; and one session's newer
    /// notification takes the place of its older one.
    #[test]
    fn wpush_06_what_is_over_or_replaced_is_not_tried_again() {
        for viewed in [false, true] {
            let mut lane = lane();
            lane.takes(about("a", Attention), at(0)).unwrap();
            lane.takes(about("b", Attention), at(0)).unwrap();
            assert!(lane.is_over("a", viewed), "it waited");
            assert!(!lane.is_over("a", viewed));
            assert_eq!(lane.goes(at(0)), Some(about("b", Attention)));
            assert!(!lane.is_over("a", viewed) && !lane.is_over("b", viewed));
            assert_eq!(lane.ends(Unreachable, at(0)).unwrap().again, None);

            lane.takes(about("b", Attention), at(0)).unwrap();
            assert!(lane.sends(at(0), Unreachable).1.is_some());
            assert!(lane.is_over("b", viewed), "it waited for another try");
            assert!(!lane.is_timed());
        }
        let mut lane = lane();
        lane.takes(about("a", Attention), at(0)).unwrap();
        lane.goes(at(0));
        lane.takes(about("b", Failed), at(0)).unwrap();
        lane.takes(about("a", Failed), at(0)).unwrap();
        lane.takes(about("a", Succeeded), at(0)).unwrap();
        assert_eq!(lane.ends(Unreachable, at(0)).unwrap().again, None);
        assert_eq!(lane.sends(at(0), Accepted).0, about("b", Failed));
        assert_eq!(lane.sends(at(0), Accepted).0, about("a", Succeeded));
        assert!(!lane.is_timed());
    }

    /// WPUSH-06 (M36): one is under way at a time. It has 10 seconds, which
    /// is said once. One that was given up then was too slow: it may have
    /// arrived, so it counts and is not tried again. An answer that came all
    /// the same is what the push service said.
    #[test]
    fn wpush_06_a_send_has_10_seconds() {
        let mut lane = lane();
        assert!(!lane.is_late(at(0)) && !lane.is_sending());
        lane.takes(about("a", Failed), at(0)).unwrap();
        lane.takes(about("b", Failed), at(0)).unwrap();
        lane.goes(at(0));
        assert!(lane.is_sending() && lane.is_idle(at(9_999)));
        assert!(!lane.is_late(at(9_999)));
        assert!(lane.is_late(at(10_000)));
        assert!(!lane.is_late(at(10_000)), "said once");
        let ended = lane.ends(Unreachable, at(10_001)).unwrap();
        assert!(matches!(ended.outcome, TooSlow) && ended.again.is_none());
        assert_eq!(lane.counted(at(59_999)), 2);
        assert_eq!(lane.counted(at(60_000)), 1, "counted from its start");
        assert!(lane.ends(Accepted, at(0)).is_none(), "none is under way");

        lane.goes(at(20_000));
        assert!(lane.is_late(at(30_000)));
        let ended = lane.ends(AskedToWait, at(30_000)).unwrap();
        assert!(matches!(ended.outcome, AskedToWait) && ended.again.is_some());
        lane.goes(at(35_000));
        lane.withholds();
        assert!(!lane.is_timed(), "it was not to be sent");
    }

    /// A browser whose notifications went off is sent nothing that waited,
    /// and has nothing remembered: what it is told once they are on again is
    /// neither a repeat nor counted. What was under way is not tried again.
    #[test]
    fn a_browser_that_turned_them_off_starts_anew() {
        let mut lane = lane();
        for session in ["a", "b", "c", "d"] {
            lane.told(&about(session, Attention), at(0));
        }
        lane.takes(about("e", Attention), at(0)).unwrap();
        lane.is_off();
        assert!(!lane.is_timed());
        lane.told(&about("a", Attention), at(0));
        lane.takes(about("e", Attention), at(0)).unwrap();
        lane.goes(at(0));
        lane.is_off();
        assert!(lane.is_sending());
        assert_eq!(lane.ends(Unreachable, at(0)).unwrap().again, None);
        assert_eq!(lane.counted(at(0)), 0);
        lane.takes(about("e", Attention), at(0)).unwrap();
        lane.goes(at(0));
        lane.is_off();
        lane.ends(Accepted, at(0));
        lane.told(&about("e", Attention), at(0));
    }
}
