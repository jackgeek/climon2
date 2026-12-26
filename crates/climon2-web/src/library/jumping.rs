//! The attention jump of a web view (#1397; web view protocol,
//! `attention_jump`): its user goes to the session that needs attention now.
//!
//! Which one that is, the monitor library says as it is asked
//! (`climon2_monitor`, `monitor/attending.rs`): the connected session whose
//! daemon changed its status last. The page names none, since what it was
//! told may be past. From then on it is a choice as `session_select` is: the
//! session is taken from whoever shows it, and its attention is acknowledged
//! once it is viewed.
//!
//! The session that it went to goes back to the loop before the answer does,
//! for the paired browser showed it last (`views::remembering`). With no
//! session that needs attention nothing changes, and the answer has the
//! library's words for that, which the terminal monitor shows too.
use super::{
    library::{Action, Choice, Event, HolderId, NO_ATTENTION},
    reference,
    stepped::Stepped,
    viewers::{Sessions, Viewers},
};
use crate::{
    asked::{Answer, Code, Refusal},
    showing::{Exchange, Viewing},
};

/// Where a jump went after which the library said `events` and its holder has
/// `selected`: nowhere when it chose nothing.
fn went(events: &[Event], selected: Option<String>) -> Result<String, Refusal> {
    let chose = events.contains(&Event::Selected);
    selected.filter(|_| chose).ok_or_else(|| Refusal {
        code: Code::Unavailable,
        text: Some(NO_ATTENTION.to_owned()),
    })
}

impl Stepped {
    /// `holder` goes to the newest session that needs attention, whose
    /// reference this is.
    pub(super) fn jumps(
        &mut self,
        holder: HolderId,
        views: &Viewers<HolderId>,
    ) -> Result<String, Refusal> {
        let events = self.acts(holder, Action::Choose(Choice::Jump), views);
        let went = went(&events, self.monitor.selected_for(holder).map(reference));
        self.hears(events);
        went
    }
}

impl<H: Copy + Eq> Viewers<H> {
    /// The user of the web view `view`, the library's `holder`, asked for
    /// the attention jump.
    pub(super) fn jumps<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        sessions: &mut S,
        exchange: &Exchange,
    ) -> Answer {
        let session = sessions.jump(holder, self)?;
        self.has(view, holder, &session, sessions);
        exchange.jumped(view, session);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    // Tests in the crate of what WKEY-07 and WSEL-01 of the web monitor
    // acceptance documents ask of the web monitor, against a monitor library
    // that the test plays and against a monitor of a home of the test's own.
    // Which session needs attention last is the library's to say, and is
    // proved in its own crate. With real sessions it is proved at the Web
    // layer (`climon2-e2e/tests/web_jump.rs`).
    use super::super::{
        stepped::tests::Stood,
        viewers::tests::{
            BUDGET, OTHER, SESSION, SIZE, Shown, controlled, restored, selection, show,
        },
    };
    use super::*;
    use crate::showing::{Ask, Presence, Report, Request, tests::VIEWED};

    const JUMP: Ask = Ask::Request(Request::Jump);

    fn none() -> Refusal {
        Refusal {
            code: Code::Unavailable,
            text: Some("No sessions need attention".to_owned()),
        }
    }

    /// The session that the library went to is the web view's as one that
    /// its user chose is: it is told its `selection` and sent a `show`, the
    /// answer has no error, and the loop is told which session it is, once.
    #[test]
    fn wkey_07_a_jump_has_the_librarys_session_chosen() {
        let mut shown = Shown::painted();
        shown.played.needs = Some(OTHER.to_owned());
        let there = controlled(OTHER, (1, 1));
        shown.played.passes.push_back(vec![(1, there)]);
        let restored = restored(SIZE, b"restored");
        shown.played.restores.insert(1, restored);
        assert_eq!(
            shown.asks([JUMP]),
            ["jump 1", &format!("restoration 1 {BUDGET}")]
        );
        assert_eq!(shown.line.jumped().as_deref(), Some(OTHER));
        assert_eq!(shown.line.jumped(), None);
        assert_eq!(shown.line.answer(), Some(Ok(())));
        assert_eq!(selection(&shown.line)["session"], OTHER);
        assert_eq!(shown.said(), [show(2, OTHER, SIZE), "restored".to_owned()]);
    }

    /// A panel that the jump was made in is no cover of its session, as with
    /// a choice (WSEL-07): the web view covers it no more until it reports so
    /// again.
    #[test]
    fn wkey_07_a_panel_that_the_jump_was_made_in_covers_its_session_no_more() {
        let mut shown = Shown::painted();
        shown.played.needs = Some(SESSION.to_owned());
        let covered = Report {
            presence: Presence::Covered,
            ..VIEWED
        };
        shown.asks([Ask::Report(covered)]);
        assert_eq!(shown.presence(), Presence::Covered);
        shown.asks([JUMP]);
        assert_eq!(shown.presence(), Presence::Undrawn);
        shown.asks([Ask::Report(covered)]);
        assert_eq!(shown.presence(), Presence::Covered);
    }

    /// With no session that needs attention the web view shows what it
    /// showed, and its answer says why, in the words of the terminal monitor.
    #[test]
    fn wkey_07_a_jump_with_no_session_to_go_to_changes_nothing() {
        let mut shown = Shown::painted();
        let before = shown.line.selection();
        assert_eq!(shown.asks([JUMP]), ["jump 1"]);
        assert_eq!(shown.line.answer(), Some(Err(none())));
        assert_eq!(shown.line.jumped(), None);
        assert_eq!(shown.presence(), Presence::Viewed);
        shown.turn();
        assert_eq!(shown.line.selection(), before);
        assert_eq!(shown.said(), [""; 0]);
    }

    /// The same of the library itself, whose one session asks for nothing.
    /// The session that the web view has selected is not taken for one.
    #[test]
    fn wkey_07_the_library_goes_to_no_session_that_needs_no_attention() {
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        for selected in [false, true] {
            if selected {
                let session = reference(&stood.stepped.monitor.rows()[0].id);
                line.ask(Ask::Request(Request::Select(session)));
                stood.turn();
                assert_eq!(line.answer(), Some(Ok(())));
            }
            let before = line.selection();
            line.ask(JUMP);
            stood.turn();
            assert_eq!(line.answer(), Some(Err(none())), "{selected}");
            assert_eq!(line.jumped(), None);
            assert_eq!(line.selection(), before);
        }
    }

    /// A jump went to the session that is selected after it, when the library
    /// says that it chose one.
    #[test]
    fn a_jump_went_where_the_library_chose() {
        let selected = || Some(SESSION.to_owned());
        let events = [Event::Attention(true), Event::Selected];
        assert_eq!(went(&events, selected()), Ok(SESSION.to_owned()));
        assert_eq!(went(&events[..1], selected()), Err(none()));
        assert_eq!(went(&events, None), Err(none()));
    }
}
