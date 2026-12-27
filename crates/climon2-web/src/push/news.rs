//! Which changes of the monitor's sessions are told by a notification
//! (resolution #927, item 11): a session that comes to need attention, and
//! a session's final outcome, each once.
//!
//! The thread that owns the monitor library says how every session stands
//! each time that changes, and the [`Watch`] compares it with what it was
//! told before. A final outcome is news only of a session that was seen
//! before it ended, as it is for a toast: what had already ended when the
//! web monitor first saw it is not told again.
use super::text::Kind;
use std::collections::BTreeMap;

/// How a session stands, as far as notifications care.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Standing {
    /// It needs attention.
    NeedsAttention,
    /// It needed attention, and its user has seen that, in any monitor.
    Acknowledged,
    /// It has not ended and needs no attention: nobody has to deal with it
    /// any more, if somebody had to.
    Unremarkable,
    /// It has not ended, and its daemon does not say now whether it needs
    /// attention: it is not connected, for one.
    Unreached,
    /// It ended and succeeded.
    Succeeded,
    /// It ended and failed.
    Failed,
}

/// One session as the monitor lists it at one moment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Sighting {
    /// The session reference.
    pub(crate) session: String,
    pub(crate) standing: Standing,
    /// Its label, as a toast about it has it.
    pub(crate) label: String,
}

/// Something to tell the user of.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Event {
    /// The session reference.
    pub(crate) session: String,
    pub(crate) kind: Kind,
    /// The session's label when it happened.
    pub(crate) label: String,
}

/// How each listed session stood when the monitor was last looked at.
#[derive(Debug, Default)]
pub(crate) struct Watch(BTreeMap<String, Standing>);

impl Watch {
    /// The monitor lists `sightings` now. What is news since the last
    /// time, in the monitor's order.
    pub(crate) fn saw(&mut self, sightings: Vec<Sighting>) -> Vec<Event> {
        let before = std::mem::take(&mut self.0);
        let mut events = Vec::new();
        for sighting in sightings {
            let earlier = before.get(&sighting.session).copied();
            self.0.insert(sighting.session.clone(), sighting.standing);
            if let Some(kind) = news(earlier, sighting.standing) {
                events.push(Event {
                    session: sighting.session,
                    kind,
                    label: sighting.label,
                });
            }
        }
        events
    }
}

/// What a session that stood as `earlier`, if it was listed, and stands as
/// `now` is news of, if anything.
fn news(earlier: Option<Standing>, now: Standing) -> Option<Kind> {
    let running = matches!(
        earlier,
        Some(
            Standing::NeedsAttention
                | Standing::Acknowledged
                | Standing::Unremarkable
                | Standing::Unreached
        )
    );
    match now {
        Standing::NeedsAttention if earlier != Some(now) => Some(Kind::Attention),
        Standing::Succeeded if running => Some(Kind::Succeeded),
        Standing::Failed if running => Some(Kind::Failed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Standing::{Acknowledged, Failed, NeedsAttention, Succeeded, Unreached, Unremarkable};

    fn sighting(session: &str, standing: Standing) -> Sighting {
        Sighting {
            session: session.to_owned(),
            standing,
            label: format!("label of {session}"),
        }
    }

    fn saw(watch: &mut Watch, sightings: &[(&str, Standing)]) -> Vec<(String, Kind)> {
        let sightings = sightings
            .iter()
            .map(|(session, standing)| sighting(session, *standing));
        let events = watch.saw(sightings.collect());
        assert!(
            events
                .iter()
                .all(|event| event.label == format!("label of {}", event.session))
        );
        events
            .into_iter()
            .map(|event| (event.session, event.kind))
            .collect()
    }

    fn told(session: &str, kind: Kind) -> (String, Kind) {
        (session.to_owned(), kind)
    }

    /// N11: each time a session comes to need attention is told once, and
    /// not again while it still does.
    #[test]
    fn wpush_02_coming_to_need_attention_is_news_once() {
        let mut watch = Watch::default();
        assert_eq!(
            saw(&mut watch, &[("a", Unremarkable), ("b", NeedsAttention)]),
            [told("b", Kind::Attention)]
        );
        assert_eq!(
            saw(&mut watch, &[("a", Unremarkable), ("b", NeedsAttention)]),
            []
        );
        assert_eq!(
            saw(&mut watch, &[("a", NeedsAttention), ("b", NeedsAttention)]),
            [told("a", Kind::Attention)]
        );
        assert_eq!(
            saw(&mut watch, &[("a", Unremarkable), ("b", Unremarkable)]),
            []
        );
        assert_eq!(
            saw(&mut watch, &[("a", NeedsAttention), ("b", NeedsAttention)]),
            [told("a", Kind::Attention), told("b", Kind::Attention)]
        );
    }

    /// N11: attention that its user has seen is no news. A session that needs
    /// attention once more after that is, and so is its outcome.
    #[test]
    fn wpush_05_attention_that_was_seen_is_no_news() {
        let mut watch = Watch::default();
        assert_eq!(saw(&mut watch, &[("a", Acknowledged)]), []);
        assert_eq!(
            saw(&mut watch, &[("a", NeedsAttention)]),
            [told("a", Kind::Attention)]
        );
        assert_eq!(saw(&mut watch, &[("a", Acknowledged)]), []);
        assert_eq!(saw(&mut watch, &[("a", Failed)]), [told("a", Kind::Failed)]);
    }

    /// N11: a final outcome is told once, of a session that was seen
    /// before it ended, whether or not it needed attention then.
    #[test]
    fn wpush_02_a_final_outcome_is_news_once_of_a_session_seen_before_it_ended() {
        let mut watch = Watch::default();
        let ended = [("a", Succeeded), ("b", Failed)];
        assert_eq!(
            saw(&mut watch, &ended),
            [],
            "what had ended is not told again"
        );
        assert_eq!(saw(&mut watch, &ended), []);
        let mut watch = Watch::default();
        saw(
            &mut watch,
            &[
                ("a", Unremarkable),
                ("b", NeedsAttention),
                ("c", NeedsAttention),
                ("d", Unremarkable),
                ("e", Unreached),
            ],
        );
        let ended = [
            ("a", Succeeded),
            ("b", Failed),
            ("c", Succeeded),
            ("d", Failed),
            ("e", Failed),
        ];
        assert_eq!(
            saw(&mut watch, &ended),
            [
                told("a", Kind::Succeeded),
                told("b", Kind::Failed),
                told("c", Kind::Succeeded),
                told("d", Kind::Failed),
                told("e", Kind::Failed)
            ]
        );
        assert_eq!(saw(&mut watch, &ended), []);
        // An outcome never changes into the other.
        assert_eq!(saw(&mut watch, &[("a", Failed), ("b", Succeeded)]), []);
    }

    /// A session that is no longer listed is forgotten: one listed again
    /// is a session first seen.
    #[test]
    fn a_session_that_left_the_list_is_first_seen_when_it_returns() {
        let mut watch = Watch::default();
        saw(&mut watch, &[("a", NeedsAttention), ("b", Unremarkable)]);
        assert_eq!(saw(&mut watch, &[]), []);
        assert_eq!(
            saw(&mut watch, &[("a", NeedsAttention), ("b", Failed)]),
            [told("a", Kind::Attention)]
        );
    }
}
