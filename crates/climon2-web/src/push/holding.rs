//! When a notification is withheld because somebody is looking (#1421;
//! resolution #927, items 16 to 20). All of it is decided here, before
//! anything is sent: a browser shows whatever it receives.
//!
//! - **A browser with a web view that can be seen** is sent nothing: that
//!   web view draws the toast. Nor is one whose web view showed the toast
//!   whole and was hidden or lost since.
//! - **While a web view is in front**, seen and focused, in whichever
//!   browser, the others are not told yet. Each event is held for the time
//!   that `web.notifications.hold_seconds` gives, from when it was found, on
//!   the web monitor's clock. When no web view is in front any more, what is
//!   held goes at once.
//! - **It is dropped**, for every browser, once its toast is dismissed in
//!   any web view, once its session is viewed in one, and once it is out of
//!   date: attention that the session no longer needs, which is all that is
//!   known of a terminal in which it was viewed, and anything of a session
//!   that is not listed any more. A session that is out of reach may need
//!   attention still.
//!
//! Every event passes through here, so with nobody looking it is held for
//! no time at all. What is held is one event for each session at most, and
//! that session is one the monitor lists: it holds no more than that list.
//!
//! The web monitor's loop and the thread that holds this both take a turn at
//! every tick, whether or not anything happens, so nothing has to wake them
//! when a time is up.
use super::{
    news::{Event, Sighting, Standing},
    text::Kind,
};
use crate::{pairing::Whose, showing::How};
use std::time::Duration;

/// Who is looking at one moment, as the web views report it, and what they
/// did with toasts since the last.
#[derive(Clone, Debug, Default)]
pub(crate) struct Looking {
    /// A web view can be seen and has the focus.
    pub(crate) in_front: bool,
    /// The paired browser of each such web view.
    pub(crate) front: Vec<Whose>,
    /// The paired browser of each web view that can be seen.
    pub(crate) visible: Vec<Whose>,
    pub(crate) viewed: Vec<Viewed>,
    pub(crate) answered: Vec<Answered>,
}

/// A session that is viewed in a web view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Viewed {
    /// The session reference.
    pub(crate) session: String,
    /// Whether the session itself is there to see. If not, there is only how
    /// it stands.
    pub(crate) drawn: bool,
}

/// What a web view did with the toast about a session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Answered {
    /// The session reference.
    pub(crate) session: String,
    pub(crate) kind: Kind,
    pub(crate) how: How,
    /// The paired browser of the web view.
    pub(crate) browser: Option<Whose>,
}

/// An event that is to be told now.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Release {
    pub(crate) event: Event,
    /// The paired browsers that are not to be told: their web views say it.
    pub(crate) but: Vec<Whose>,
}

/// An event that is not told yet.
#[derive(Debug)]
struct Held {
    event: Event,
    /// When it is told at the latest.
    until: Duration,
    /// The paired browsers whose web views showed its toast.
    shown: Vec<Whose>,
}

impl Event {
    /// Its session as `sightings` list it, if they do.
    pub(super) fn listed<'a>(&self, sightings: &'a [Sighting]) -> Option<&'a Sighting> {
        let mut listed = sightings.iter();
        listed.find(|sighting| sighting.session == self.session)
    }

    /// Whether it is still to be told while the monitor lists `sightings`.
    pub(super) fn holds(&self, sightings: &[Sighting]) -> bool {
        self.listed(sightings).is_some_and(|now| match self.kind {
            Kind::Attention => {
                [Standing::NeedsAttention, Standing::Unreached].contains(&now.standing)
            }
            _ => true,
        })
    }

    /// Whether `answered` is about its toast, and says `how`.
    fn was(&self, answered: &Answered, how: How) -> bool {
        let its = (&answered.session, answered.kind, answered.how);
        its == (&self.session, self.kind, how)
    }

    /// Whether its toast was dismissed in a web view.
    pub(super) fn is_dismissed(&self, looking: &Looking) -> bool {
        let mut answered = looking.answered.iter();
        answered.any(|answered| self.was(answered, How::Dismissed))
    }

    /// Whether its session is viewed in a web view that shows what happened.
    pub(super) fn is_viewed(&self, looking: &Looking) -> bool {
        looking.viewed.iter().any(|viewed| self.shows_in(viewed))
    }

    /// Whether who views `viewed` sees what happened. How a session stands
    /// tells an outcome; it does not tell that one out of reach needs
    /// attention.
    fn shows_in(&self, viewed: &Viewed) -> bool {
        let told = viewed.drawn || self.kind != Kind::Attention;
        told && viewed.session == self.session
    }
}

impl Held {
    /// Why nobody is to be told of it, with `looking` as it is now, if so.
    fn dealt_with(&self, looking: &Looking) -> Option<&'static str> {
        if self.event.is_dismissed(looking) {
            return Some("toast dismissed");
        }
        self.event.is_viewed(looking).then_some("session viewed")
    }

    /// Keeps which browsers' web views showed its toast.
    fn hears(&mut self, looking: &Looking) {
        let answered = looking.answered.iter();
        let shown = answered.filter(|answered| self.event.was(answered, How::Shown));
        let browsers: Vec<_> = shown.filter_map(|shown| shown.browser.clone()).collect();
        self.shown.extend(browsers);
    }

    /// It as it is told now, with `looking` as it is.
    fn released(self, looking: &Looking) -> Release {
        let Self {
            event, shown: but, ..
        } = self;
        let but = but.into_iter().chain(looking.visible.iter().cloned());
        Release {
            event,
            but: but.collect(),
        }
    }

    /// Records, at the most detailed level alone, that nobody is told of it,
    /// for `reason`.
    fn dropped(&self, reason: &str) {
        let Event { session, kind, .. } = &self.event;
        let kind = kind.word();
        tracing::trace!(kind, session, reason, "notification withheld");
    }
}

/// The events that are not told yet, the oldest first.
#[derive(Debug)]
pub(super) struct Holding {
    /// How long one is held while a web view is in front.
    hold: Duration,
    held: Vec<Held>,
}

impl Holding {
    pub(super) fn new(hold: Duration) -> Self {
        Self {
            hold,
            held: Vec::new(),
        }
    }

    /// The monitor lists `sightings` now: what is out of date by that is
    /// told to nobody.
    pub(super) fn lists(&mut self, sightings: &[Sighting]) {
        self.held.retain(|held| {
            let holds = held.event.holds(sightings);
            if !holds {
                held.dropped("out of date");
            }
            holds
        });
    }

    /// `event` was found at `now`. The same of a session that was out of
    /// reach meanwhile is held already, and no longer for that.
    pub(super) fn takes(&mut self, event: Event, now: Duration) {
        let mut held = self.held.iter();
        if held.any(|held| held.event.session == event.session) {
            return;
        }
        self.held.push(Held {
            event,
            until: now.saturating_add(self.hold),
            shown: Vec::new(),
        });
    }

    /// What is to be told at `now`, with `looking` as it is, the oldest
    /// first. It is held no more, and nor is what somebody dealt with.
    pub(super) fn turn(&mut self, now: Duration, looking: &Looking) -> Vec<Release> {
        self.held.retain_mut(|held| {
            held.hears(looking);
            let dealt_with = held.dealt_with(looking);
            dealt_with.iter().for_each(|reason| held.dropped(reason));
            dealt_with.is_none()
        });
        let due = |held: &mut Held| !looking.in_front || held.until <= now;
        let due = self.held.extract_if(.., due);
        due.map(|held| held.released(looking)).collect()
    }
}

#[cfg(test)]
mod tests {
    // WPUSH-04 of the web monitor acceptance documents, in the crate. Each
    // expectation is written from that row and from resolution #927, items
    // 16 to 20 and 28.
    use super::*;
    use crate::{
        key::PublicKey,
        log::tests::{Held as Log, logged},
        push::tests::sighting,
    };

    const HOLD: Duration = Duration::from_secs(15);
    /// When the events of these tests are found.
    const T0: Duration = Duration::from_secs(100);

    fn at(millis: u64) -> Duration {
        T0 + Duration::from_millis(millis)
    }

    fn browser(address: &str) -> Whose {
        Whose::of(PublicKey::nobody(), address)
    }

    fn event(session: &str, kind: Kind) -> Event {
        Event {
            session: session.to_owned(),
            kind,
            label: format!("label of {session}"),
        }
    }

    /// Holds the events of `kind` about `sessions`, found at [`T0`].
    fn holding(kind: Kind, sessions: &[&str]) -> Holding {
        let mut holding = Holding::new(HOLD);
        for session in sessions {
            holding.takes(event(session, kind), T0);
        }
        holding
    }

    fn in_front() -> Looking {
        Looking {
            in_front: true,
            ..Looking::default()
        }
    }

    fn answered(session: &str, kind: Kind, how: How) -> Looking {
        let answered = Answered {
            session: session.to_owned(),
            kind,
            how,
            browser: Some(browser("desk")),
        };
        Looking {
            answered: vec![answered],
            ..in_front()
        }
    }

    fn viewed(session: &str, drawn: bool) -> Looking {
        let session = session.to_owned();
        Looking {
            viewed: vec![Viewed { session, drawn }],
            ..in_front()
        }
    }

    /// The sessions told of at `now`.
    fn told(holding: &mut Holding, now: Duration, looking: &Looking) -> Vec<String> {
        let released = holding.turn(now, looking).into_iter();
        released.map(|release| release.event.session).collect()
    }

    /// N17, N18: with no web view in front every event is told at once, the
    /// oldest first, but to a browser with a web view that can be seen.
    #[test]
    fn wpush_04_with_nobody_in_front_all_is_told_at_once_but_where_it_is_seen() {
        let mut holding = holding(Kind::Failed, &["b", "a"]);
        assert!(!holding.held.is_empty());
        let looking = Looking {
            visible: vec![browser("desk")],
            ..Looking::default()
        };
        let release = |session| Release {
            event: event(session, Kind::Failed),
            but: vec![browser("desk")],
        };
        assert_eq!(holding.turn(T0, &looking), [release("b"), release("a")]);
        assert!(holding.held.is_empty());
        assert_eq!(holding.turn(at(15_000), &looking), []);
    }

    /// N18: while a web view is in front an event is held for the whole
    /// time and no longer. Without one it goes at once. A time of none holds
    /// nothing.
    #[test]
    fn wpush_04_an_event_is_held_while_a_web_view_is_in_front_and_no_longer_than_the_hold() {
        let mut timed = holding(Kind::Attention, &["a"]);
        timed.takes(event("b", Kind::Attention), at(1));
        assert_eq!(told(&mut timed, T0, &in_front()), [""; 0]);
        assert_eq!(told(&mut timed, at(14_999), &in_front()), [""; 0]);
        assert_eq!(told(&mut timed, at(15_000), &in_front()), ["a"]);
        assert_eq!(told(&mut timed, at(15_001), &in_front()), ["b"]);

        let mut left = holding(Kind::Attention, &["a"]);
        assert_eq!(told(&mut left, at(1), &in_front()), [""; 0]);
        assert_eq!(told(&mut left, at(2), &Looking::default()), ["a"]);

        let mut none = Holding::new(Duration::ZERO);
        none.takes(event("a", Kind::Attention), T0);
        assert_eq!(told(&mut none, T0, &in_front()), ["a"]);
    }

    /// N18: an event is told to nobody once its own toast is dismissed or
    /// its session is viewed, also in the turn that it is due in. The
    /// dismissal of another toast, or a view of another session, is nothing
    /// to it.
    #[test]
    fn wpush_04_an_event_that_was_dealt_with_is_told_to_nobody() {
        let dismissed = |session, kind| answered(session, kind, How::Dismissed);
        for dealt_with in [dismissed("a", Kind::Attention), viewed("a", true)] {
            for now in [at(1), at(15_000)] {
                let mut holding = holding(Kind::Attention, &["a", "b"]);
                let looking = Looking {
                    in_front: false,
                    ..dealt_with.clone()
                };
                assert_eq!(told(&mut holding, now, &looking), ["b"], "{looking:?}");
                assert!(holding.held.is_empty());
            }
        }
        for other in [
            dismissed("b", Kind::Attention),
            dismissed("a", Kind::Failed),
            answered("a", Kind::Attention, How::Blocked),
            viewed("b", true),
            viewed("a", false),
        ] {
            let mut holding = holding(Kind::Attention, &["a"]);
            assert_eq!(told(&mut holding, at(1), &other), [""; 0]);
            assert_eq!(told(&mut holding, at(2), &Looking::default()), ["a"]);
        }
    }

    /// N18: an outcome is told by how its session stands, also when nothing
    /// of the session is there to see.
    #[test]
    fn wpush_04_an_outcome_is_viewed_also_where_nothing_was_kept_of_its_session() {
        for drawn in [true, false] {
            let mut holding = holding(Kind::Failed, &["a", "b"]);
            assert_eq!(holding.turn(at(1), &viewed("a", drawn)), []);
            assert_eq!(told(&mut holding, at(2), &Looking::default()), ["b"]);
        }
    }

    /// N17: a browser whose web view showed the toast whole is not told
    /// later, though that web view is hidden or lost by then. One whose web
    /// view did not come to show it is.
    #[test]
    fn wpush_04_a_browser_that_showed_the_toast_is_not_told_again() {
        let mut holding = holding(Kind::Attention, &["a", "b"]);
        let shown = answered("a", Kind::Attention, How::Shown);
        assert_eq!(holding.turn(at(1), &shown), []);
        let seen = Looking {
            visible: vec![browser("phone")],
            ..Looking::default()
        };
        let released = holding.turn(at(2), &seen);
        let but: Vec<_> = released.into_iter().map(|release| release.but).collect();
        assert_eq!(
            but,
            [
                vec![browser("desk"), browser("phone")],
                vec![browser("phone")]
            ]
        );
    }

    /// N18, N20: attention that its session no longer needs is told to
    /// nobody, and so is anything of a session that is not listed any more.
    /// A session that is out of reach may need attention still, and is held
    /// from when it first did. An outcome stays one.
    #[test]
    fn wpush_04_what_is_out_of_date_is_told_to_nobody() {
        let listed = |standing| [sighting("a", standing, "a"), sighting("b", standing, "b")];
        for (standing, kept) in [
            (Standing::NeedsAttention, true),
            (Standing::Unreached, true),
            (Standing::Unremarkable, false),
            (Standing::Succeeded, false),
        ] {
            let mut holding = holding(Kind::Attention, &["b"]);
            holding.lists(&listed(standing));
            assert_eq!(!holding.held.is_empty(), kept, "{standing:?}");
        }
        let mut again = holding(Kind::Attention, &["a"]);
        again.takes(event("a", Kind::Attention), at(9_000));
        assert_eq!(told(&mut again, at(15_000), &in_front()), ["a"]);
        assert!(again.held.is_empty(), "one event for a session");

        let mut ended = holding(Kind::Failed, &["b", "gone"]);
        ended.lists(&listed(Standing::Failed));
        assert_eq!(told(&mut ended, at(1), &Looking::default()), ["b"]);
    }

    /// Each event that is told to nobody is one record at the most detailed
    /// level, with its kind, its session and the reason, and nothing that
    /// the session says.
    #[test]
    fn wpush_04_what_is_told_to_nobody_is_recorded_at_the_most_detailed_level() {
        let log = Log::with_room(usize::MAX);
        logged(&log, |_| {
            let mut holding = holding(Kind::Attention, &["a", "b", "c"]);
            let mut looking = answered("a", Kind::Attention, How::Dismissed);
            looking.viewed = viewed("b", true).viewed;
            holding.turn(at(1), &looking);
            holding.lists(&[]);
        });
        let text = log.text();
        let records: Vec<&str> = text.lines().collect();
        assert_eq!(records.len(), 3, "{text}");
        let reasons = [
            ("a", "toast dismissed"),
            ("b", "session viewed"),
            ("c", "out of date"),
        ];
        for (record, (session, reason)) in records.iter().zip(reasons) {
            let said = format!(
                "notification withheld kind=\"attention\" session=\"{session}\" reason=\"{reason}\""
            );
            assert!(
                record.contains(" TRACE ") && record.trim_end().ends_with(&said),
                "{record}"
            );
        }
        assert!(!text.contains("label of"), "{text}");
    }
}
