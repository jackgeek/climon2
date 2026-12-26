//! What becomes of an event after it was told (#1422; resolution #1134,
//! items 34 and 36). A notification that did not reach a push service is
//! tried again only while its event still stands, and attention is told
//! again only once its session was viewed.
//!
//! One event is remembered for each session, the last that was told, and no
//! longer than the monitor lists the session or until somebody viewed it. So
//! this holds no more than that list.
use super::{
    holding::Looking,
    news::{Event, Sighting, Standing},
};
use std::collections::BTreeMap;

/// What was told of `session` is over: it is not tried again.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Over {
    /// The session reference.
    pub(super) session: String,
    /// The session was viewed too, or is listed no more: nothing is to be
    /// remembered of what was told of it.
    pub(super) viewed: bool,
}

/// An event that was told, and whether it was said to be over.
#[derive(Debug)]
struct Told {
    event: Event,
    over: bool,
}

impl Told {
    /// What `sightings` say of it, if that is new.
    fn lists(&mut self, sightings: &[Sighting]) -> Option<Over> {
        let listed = self.event.listed(sightings).map(|now| now.standing);
        if matches!(listed, None | Some(Standing::Acknowledged)) {
            return Some(self.ends(true));
        }
        (!self.event.holds(sightings)).then(|| self.over())?
    }

    /// What `looking` says of it, if that is new.
    fn looks(&mut self, looking: &Looking) -> Option<Over> {
        if self.event.is_viewed(looking) {
            return Some(self.ends(true));
        }
        self.event.is_dismissed(looking).then(|| self.over())?
    }

    /// It is over, which is said once.
    fn over(&mut self) -> Option<Over> {
        (!std::mem::replace(&mut self.over, true)).then(|| self.ends(false))
    }

    fn ends(&self, viewed: bool) -> Over {
        let session = self.event.session.clone();
        Over { session, viewed }
    }
}

/// The last event that was told of each session.
#[derive(Debug, Default)]
pub(super) struct Past(BTreeMap<String, Told>);

impl Past {
    /// `event` is told now.
    pub(super) fn tells(&mut self, event: &Event) {
        let told = Told {
            event: event.clone(),
            over: false,
        };
        self.0.insert(event.session.clone(), told);
    }

    /// What is over by `ends`. One that was viewed is remembered no more.
    fn ends(&mut self, ends: impl Fn(&mut Told) -> Option<Over>) -> Vec<Over> {
        let over: Vec<Over> = self.0.values_mut().filter_map(ends).collect();
        for over in over.iter().filter(|over| over.viewed) {
            self.0.remove(&over.session);
        }
        over
    }

    /// The monitor lists `sightings` now: what is over by that.
    pub(super) fn lists(&mut self, sightings: &[Sighting]) -> Vec<Over> {
        self.ends(|told| told.lists(sightings))
    }

    /// Who looks is `looking` now: what is over by that.
    pub(super) fn looks(&mut self, looking: &Looking) -> Vec<Over> {
        self.ends(|told| told.looks(looking))
    }
}

#[cfg(test)]
mod tests {
    // WPUSH-05 and WPUSH-06 of the web monitor acceptance documents: what
    // ends a retry, and what lets attention be told again. Each expectation
    // is written from those rows and from resolution #1134, items 34 and 36.
    use super::*;
    use crate::push::{
        holding::{Answered, Viewed},
        lane::tests::whose,
        tests::sighting,
        text::Kind,
    };
    use crate::showing::How;

    fn told(kind: Kind) -> Past {
        let mut past = Past::default();
        for session in ["a", "b"] {
            past.tells(&Event {
                session: session.to_owned(),
                kind,
                label: String::new(),
            });
        }
        past
    }

    fn listed(standing: Standing) -> [Sighting; 2] {
        [
            sighting("a", standing, ""),
            sighting("b", Standing::NeedsAttention, ""),
        ]
    }

    fn over(viewed: bool) -> [Over; 1] {
        [Over {
            session: "a".to_owned(),
            viewed,
        }]
    }

    /// Attention that is no longer needed is over, once, and it is over again
    /// as viewed when its user viewed it. One that left the list, or was
    /// viewed in any monitor, is over as viewed, and then forgotten. One that
    /// cannot be reached still stands.
    #[test]
    fn wpush_06_attention_is_over_when_it_is_no_longer_needed() {
        for standing in [Standing::Unremarkable, Standing::Failed] {
            let mut past = told(Kind::Attention);
            assert_eq!(past.lists(&listed(Standing::NeedsAttention)), []);
            assert_eq!(past.lists(&listed(Standing::Unreached)), []);
            assert_eq!(past.lists(&listed(standing)), over(false));
            assert_eq!(past.lists(&listed(standing)), []);
            assert_eq!(past.lists(&listed(Standing::Acknowledged)), over(true));
            assert_eq!(past.lists(&listed(Standing::Acknowledged)), []);
            assert_eq!(past.lists(&listed(standing)), []);
        }
        let mut past = told(Kind::Attention);
        assert_eq!(
            past.lists(&listed(Standing::NeedsAttention)[1..]),
            over(true)
        );
        assert_eq!(past.0.len(), 1);
    }

    /// An outcome stands for as long as the session is listed and nobody has
    /// seen it.
    #[test]
    fn wpush_06_an_outcome_is_over_when_it_was_seen_or_its_session_is_gone() {
        let mut past = told(Kind::Failed);
        assert_eq!(past.lists(&listed(Standing::Failed)), []);
        assert_eq!(past.lists(&listed(Standing::Failed)[1..]), over(true));
    }

    /// What is viewed in a web view is over as viewed, and a toast that was
    /// dismissed is over as not viewed, once.
    #[test]
    fn wpush_06_what_was_viewed_or_dismissed_in_a_web_view_is_over() {
        let views = Looking {
            viewed: vec![Viewed {
                session: "a".to_owned(),
                drawn: true,
            }],
            ..Looking::default()
        };
        let dismisses = |kind, how| Looking {
            answered: vec![Answered {
                session: "a".to_owned(),
                kind,
                how,
                browser: Some(whose("desk")),
            }],
            ..Looking::default()
        };
        for kind in [Kind::Attention, Kind::Failed] {
            let mut past = told(kind);
            assert_eq!(past.looks(&Looking::default()), []);
            assert_eq!(past.looks(&dismisses(kind, How::Shown)), []);
            assert_eq!(past.looks(&dismisses(Kind::Succeeded, How::Dismissed)), []);
            assert_eq!(past.looks(&dismisses(kind, How::Dismissed)), over(false));
            assert_eq!(past.looks(&dismisses(kind, How::Dismissed)), []);
            assert_eq!(past.looks(&views), over(true));
            assert_eq!(past.looks(&views), []);
        }
    }

    /// The last event that was told of a session is the one that counts.
    #[test]
    fn what_is_told_later_stands_for_itself() {
        let mut past = told(Kind::Attention);
        assert_eq!(past.lists(&listed(Standing::Failed)), over(false));
        past.tells(&Event {
            session: "a".to_owned(),
            kind: Kind::Failed,
            label: String::new(),
        });
        assert_eq!(past.lists(&listed(Standing::Failed)), []);
        assert_eq!(past.0.len(), 2);
    }
}
