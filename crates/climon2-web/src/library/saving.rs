//! The saves of annotations that wait for an answer (#1403; resolution
//! #1138): each `annotations_set` that passed the web monitor's own check
//! has exactly one answer, whatever becomes of its session.
//!
//! The monitor library answers a save once: at once when the session's
//! annotations cannot be changed now, when the session's daemon or its
//! relay answered, when that did not answer in the time it has, and when
//! the connection to it was lost. Its words then are the reason, cut to
//! what a message holds. A save whose session is listed no longer is
//! answered `gone` here, so that it does not wait for a session that
//! nothing is heard of again.
//!
//! No more saves wait than there are web views: a web view is read no
//! further until its request has its `result`, and a save of one that is
//! gone waits no longer.
use super::{
    library::{
        SessionAt,
        annotations::{Annotated, Change},
    },
    viewers::{Sessions, Viewers},
};
use crate::{
    asked::{Answer, Code, Refusal},
    board::fitted,
    showing::Exchange,
};

/// A save that the library was asked for and has not answered.
#[derive(Debug)]
struct Waiting<H> {
    holder: H,
    session: SessionAt,
    change: Change,
}

/// The saves that wait, in the order they were asked, and the answers
/// that their web views were not given yet.
#[derive(Debug)]
pub(super) struct Saves<H> {
    waiting: Vec<Waiting<H>>,
    answered: Vec<(H, Answer)>,
}

impl<H> Default for Saves<H> {
    fn default() -> Self {
        Self {
            waiting: Vec::new(),
            answered: Vec::new(),
        }
    }
}

/// What the library's answer to a save is to a web view: it was stored,
/// or it is not available, with the library's reason.
fn said(result: Result<(), String>) -> Answer {
    result.map_err(|why| Refusal {
        code: Code::Unavailable,
        text: Some(fitted(&why)),
    })
}

impl<H: Copy + Eq> Saves<H> {
    /// The save of `holder` came to `answer` without the library.
    pub(super) fn answers(&mut self, holder: H, answer: Answer) {
        self.answered.push((holder, answer));
    }

    /// `holder` waits for the library's answer to `change` of `session`.
    /// A web view waits for one answer at a time, so an earlier wait of
    /// its is over.
    pub(super) fn awaits(&mut self, holder: H, session: SessionAt, change: Change) {
        self.waiting.retain(|waiting| waiting.holder != holder);
        self.waiting.push(Waiting {
            holder,
            session,
            change,
        });
    }

    /// The library said `annotated` of `session`. An answer to a save is
    /// for the web view that asked first for that change of that session
    /// and still waits. That another monitor changed a value is no answer:
    /// every web view is told the session's row as it is now.
    pub(super) fn heard(&mut self, session: &SessionAt, annotated: Annotated) {
        let Annotated::Saved { change, result } = annotated else {
            return;
        };
        let asked = |waiting: &Waiting<H>| waiting.session == *session && waiting.change == change;
        if let Some(at) = self.waiting.iter().position(asked) {
            let holder = self.waiting.remove(at).holder;
            self.answers(holder, said(result));
        }
    }

    /// `holder` is gone: it waits for nothing, and is answered nothing.
    pub(super) fn parted(&mut self, holder: H) {
        self.waiting.retain(|waiting| waiting.holder != holder);
        self.answered.retain(|(answered, _)| *answered != holder);
    }

    /// While a save waits, the sessions that are listed are `listed`: a
    /// save of a session that is not among them is answered `gone`.
    pub(super) fn lists(&mut self, listed: impl FnOnce() -> Vec<SessionAt>) {
        if self.waiting.is_empty() {
            return;
        }
        let listed = listed();
        let waiting = std::mem::take(&mut self.waiting);
        for waiting in waiting {
            if listed.contains(&waiting.session) {
                self.waiting.push(waiting);
            } else {
                let gone = Refusal {
                    code: Code::Gone,
                    text: None,
                };
                self.answers(waiting.holder, Err(gone));
            }
        }
    }

    /// Whether a save waits for its answer.
    pub(super) fn wait(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// The answers since the last call, in the order they came.
    pub(super) fn take(&mut self) -> Vec<(H, Answer)> {
        std::mem::take(&mut self.answered)
    }
}

impl<H: Copy + Eq> Viewers<H> {
    /// Leaves each answer to a save on `exchange` for the web view that
    /// asked. A web view that is gone is left nothing.
    pub(super) fn saved<S: Sessions<Holder = H>>(&self, sessions: &mut S, exchange: &Exchange) {
        for (holder, answer) in sessions.saved() {
            let mut views = self.views.iter();
            let asked = views.find(|(_, viewer)| viewer.holder == holder);
            if let Some((view, _)) = asked {
                exchange.answer(*view, answer);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // WANN-05 and WANN-06 of the web monitor acceptance documents, in the
    // crate: each save has exactly one answer, for the web view that asked.
    // Each expectation is written from the web view protocol's page for
    // `annotations_set` and its Errors, against a monitor library that the
    // test plays.
    use super::super::{
        library::annotations::{Color, Fields, Name},
        viewers::tests::{SESSION, Shown},
    };
    use super::*;
    use crate::{
        annotating::Save,
        showing::{Ask, Listed, Request, tests::VIEWED},
    };

    fn session(last: u8) -> SessionAt {
        let id = format!("0d5c0000-0000-4000-8000-0000000000{last:02x}");
        SessionAt::local(id.parse().unwrap())
    }

    fn named(name: &str) -> Change {
        Change::new(Some(Name::new(name.to_owned())), None, None).unwrap()
    }

    fn coloured(colour: Color) -> Change {
        Change::new(None, Some(Some(colour)), None).unwrap()
    }

    fn saved(change: Change, result: Result<(), &str>) -> Annotated {
        Annotated::Saved {
            change,
            result: result.map_err(str::to_owned),
        }
    }

    fn unavailable(text: &str) -> Answer {
        Err(Refusal {
            code: Code::Unavailable,
            text: Some(text.to_owned()),
        })
    }

    const GONE: Answer = Err(Refusal {
        code: Code::Gone,
        text: None,
    });

    /// The library's answer to a save is for the web view that asked for
    /// that change of that session, once. Stored is no error. Why it was
    /// not stored is `unavailable` with the library's reason.
    #[test]
    fn a_save_has_one_answer_for_the_web_view_that_asked() {
        let mut saves = Saves::default();
        assert_eq!(saves.take(), []);
        saves.awaits(1, session(1), named("api"));
        saves.awaits(2, session(1), coloured(Color::Red));
        saves.awaits(3, session(2), named("api"));
        assert_eq!(saves.take(), [], "none is answered yet");
        saves.heard(&session(2), saved(named("api"), Ok(())));
        assert_eq!(saves.take(), [(3, Ok(()))]);
        saves.heard(&session(1), saved(coloured(Color::Red), Err("timeout")));
        saves.heard(&session(1), saved(named("api"), Ok(())));
        assert_eq!(saves.take(), [(2, unavailable("timeout")), (1, Ok(()))]);
        assert_eq!(saves.take(), [], "each is said once");
        // An answer that nobody waits for is nobody's.
        saves.heard(&session(1), saved(named("api"), Ok(())));
        saves.awaits(1, session(1), named("api"));
        saves.heard(&session(2), saved(named("api"), Ok(())));
        saves.heard(&session(1), saved(named("web"), Ok(())));
        assert_eq!(saves.take(), []);
        // That another monitor changed a value answers no save.
        let all = Fields {
            name: true,
            color: true,
            note: true,
        };
        saves.heard(&session(1), Annotated::Elsewhere(all));
        assert_eq!(saves.take(), []);
        saves.heard(&session(1), saved(named("api"), Ok(())));
        assert_eq!(saves.take(), [(1, Ok(()))]);
    }

    /// WANN-05 (AN17): two web views that save the same change of one
    /// session are answered one each, in the order they asked.
    #[test]
    fn wann_05_the_same_save_from_two_web_views_has_an_answer_each() {
        let mut saves = Saves::default();
        saves.awaits(2, session(1), named("api"));
        saves.awaits(1, session(1), named("api"));
        saves.heard(&session(1), saved(named("api"), Err("refused")));
        assert_eq!(saves.take(), [(2, unavailable("refused"))]);
        saves.heard(&session(1), saved(named("api"), Ok(())));
        assert_eq!(saves.take(), [(1, Ok(()))]);
        saves.heard(&session(1), saved(named("api"), Ok(())));
        assert_eq!(saves.take(), []);
    }

    /// A web view waits for one answer at a time: when it asks again, its
    /// earlier wait is over. One that is gone waits for nothing and is
    /// answered nothing, and the others wait on.
    #[test]
    fn a_web_view_waits_for_one_answer_and_a_gone_one_for_none() {
        let mut saves = Saves::default();
        saves.awaits(1, session(1), named("api"));
        saves.awaits(2, session(1), named("db"));
        saves.awaits(1, session(1), named("web"));
        saves.heard(&session(1), saved(named("api"), Ok(())));
        assert_eq!(saves.take(), [], "the earlier wait is over");
        saves.heard(&session(1), saved(named("web"), Ok(())));
        assert_eq!(saves.take(), [(1, Ok(()))]);

        saves.awaits(1, session(1), named("api"));
        saves.answers(1, GONE);
        saves.answers(2, GONE);
        saves.parted(1);
        assert_eq!(saves.take(), [(2, GONE)]);
        saves.heard(&session(1), saved(named("api"), Ok(())));
        assert_eq!(saves.take(), [], "it waits no longer");
        saves.heard(&session(1), saved(named("db"), Ok(())));
        assert_eq!(saves.take(), [(2, Ok(()))], "the other waited on");
    }

    /// A save of a session that is listed no longer is answered `gone`,
    /// and one of a session that is still listed waits on. The list is
    /// asked for only while a save waits.
    #[test]
    fn a_save_of_a_session_that_is_listed_no_longer_is_gone() {
        let mut saves = Saves::default();
        saves.lists(|| panic!("nothing waits"));
        saves.awaits(1, session(1), named("api"));
        saves.awaits(2, session(2), named("api"));
        saves.awaits(3, session(3), named("api"));
        saves.lists(|| vec![session(1), session(2), session(3)]);
        assert_eq!(saves.take(), []);
        saves.lists(|| vec![session(2)]);
        assert_eq!(saves.take(), [(1, GONE), (3, GONE)]);
        saves.heard(&session(1), saved(named("api"), Ok(())));
        assert_eq!(saves.take(), [], "it was answered");
        saves.heard(&session(2), saved(named("api"), Ok(())));
        assert_eq!(saves.take(), [(2, Ok(()))]);
        saves.lists(|| panic!("nothing waits any more"));
    }

    /// The library's reason is cut to what a message holds.
    #[test]
    fn a_reason_that_goes_on_is_cut() {
        let mut saves = Saves::default();
        saves.awaits(1, session(1), named("api"));
        let long = "why ".repeat(100_000);
        saves.heard(&session(1), saved(named("api"), Err(&long)));
        let answered = saves.take();
        let [(1, Err(refusal))] = &answered[..] else {
            panic!("{answered:?}");
        };
        let text = refusal.text.as_deref().unwrap();
        assert!(text.len() <= crate::board::TEXT_MOST, "{}", text.len());
        assert!(text.starts_with("why why ") && text.ends_with('…'));
    }

    /// A web view's save is asked of the library for its holder, and what
    /// the library answers a holder is left for that holder's web view
    /// alone. An answer for a holder that is no web view's is nobody's.
    #[test]
    fn an_answer_is_left_for_the_web_view_of_its_holder() {
        let mut shown = Shown::new();
        let other = shown.exchange.line(VIEWED);
        shown.turn();
        shown.played.asked();
        let save = Save {
            session: SESSION.to_owned(),
            change: named("api"),
        };
        let asked = shown.asks([Ask::Request(Request::Listed(Listed::Save(save.clone())))]);
        assert_eq!(asked, [format!("save 1 {SESSION}")]);
        assert_eq!(shown.line.answer(), None, "the library has not answered");
        other.ask(Ask::Request(Request::Listed(Listed::Save(save))));
        shown.turn();
        assert_eq!(shown.played.asked(), [format!("save 2 {SESSION}")]);
        shown.played.saved = vec![(2, unavailable("Not connected")), (7, Ok(()))];
        shown.turn();
        assert_eq!(other.answer(), Some(unavailable("Not connected")));
        assert_eq!(shown.line.answer(), None);
        shown.played.saved = vec![(1, Ok(()))];
        shown.turn();
        assert_eq!(shown.line.answer(), Some(Ok(())));
        assert_eq!(other.answer(), None);
    }
}
