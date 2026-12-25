//! The copy panel's snapshot (#1380; resolution #1143, W5; #1137): the
//! screen and history of the session that a web view shows, as plain text
//! from the monitor library and never from what a browser drew.
//!
//! A web view gets one of what it may see and of nothing else: of the
//! session it selected, while it shows that session live or as its history.
//! The take control screen has none, so a session that another web view
//! shows, or another client controls, is not read here. The library takes
//! it, of `web.limits.show_bytes` at most, and only while the monitor's
//! memory has room for it, where it counts until it was sent.
use super::{
    library::{HolderId, Line, Refused, Snapshot as Taken},
    stepped::{Stepped, refusal},
    viewers::{Sessions, Standing, Viewers},
};
use crate::{
    asked::{Answer, Code, Refusal},
    showing::{Exchange, Viewing},
    snapshot::{Plain, Snapshot},
};
use std::sync::Arc;

impl Plain for Taken {
    fn row(&self, index: usize) -> Option<(&str, bool)> {
        let line = self.lines().get(index);
        line.map(|Line { text, wraps }| (&**text, *wraps))
    }

    fn older_omitted(&self) -> bool {
        self.left_out()
    }
}

impl Standing {
    /// The session reference of the session that a web view may have a
    /// snapshot of: the one it shows, live or as history.
    pub(super) fn copied(&self) -> Option<&str> {
        let shows = matches!(self.view, "live" | "history");
        self.session.as_deref().filter(|_| shows)
    }
}

/// Why the library took no snapshot, as the protocol says it.
fn code(refused: Refused) -> Code {
    match refused {
        Refused::NoContent => Code::Unavailable,
        Refused::TooLarge => Code::TooLarge,
        Refused::NoRoom => Code::NoRoom,
    }
}

impl<H: Copy + Eq> Viewers<H> {
    /// The web view `view`, the library's `holder`, asked for a snapshot of
    /// `session`. When it may have one, that is on `exchange` for it.
    pub(super) fn copies<S: Sessions<Holder = H>>(
        &self,
        view: Viewing,
        holder: H,
        session: &str,
        sessions: &S,
        exchange: &Exchange,
    ) -> Answer {
        if sessions.standing(holder).copied() != Some(session) {
            return Err(refusal(Code::Unavailable));
        }
        let snapshot = sessions.snapshot(holder, self.budget)?;
        exchange.copy(view, session, snapshot);
        Ok(())
    }
}

impl Stepped {
    /// A snapshot of the session that `holder` selected, of `limit` bytes at
    /// most.
    pub(super) fn copy_of(&self, holder: HolderId, limit: usize) -> Result<Snapshot, Refusal> {
        let selected = self.monitor.selected_for(holder);
        let id = selected.ok_or(refusal(Code::Unavailable))?;
        given(self.monitor.snapshot(id, limit))
    }
}

/// What the library took, for a web view.
fn given(taken: Result<Taken, Refused>) -> Result<Snapshot, Refusal> {
    match taken {
        Ok(taken) => Ok(Arc::new(taken)),
        Err(refused) => Err(refusal(code(refused))),
    }
}

#[cfg(test)]
mod tests {
    // WTERM-08 of the web monitor acceptance documents, in the crate,
    // against a monitor library that the test plays. That real sessions are
    // copied whole is proved at the Web layer
    // (`climon2-e2e/tests/web_snapshot.rs`). Each expectation is written
    // from that row and from resolutions #1137 and #1143.
    use super::super::{
        stepped::tests::Stood,
        tests::LOCAL,
        viewers::tests::{OTHER, SESSION, Shown, controlled},
    };
    use super::*;
    use crate::{
        showing::{Act, Ask, Request, tests::VIEWED},
        snapshot::tests::rows,
    };

    fn take(session: &str) -> Ask {
        Ask::Request(Request::OfSelected(Act::Copy, session.to_owned()))
    }

    /// A web view that shows [`SESSION`] as `view`, of which the library
    /// gives a snapshot.
    fn shown(view: &'static str) -> Shown {
        let mut shown = Shown::new();
        stands(&mut shown, SESSION, view);
        shown.played.snapshot = Some(Arc::new(rows(1, "text")));
        shown
    }

    fn stands(shown: &mut Shown, session: &str, view: &'static str) {
        let standing = Standing {
            view,
            ..controlled(session, (1, 1))
        };
        shown.played.stands.insert(1, standing);
    }

    /// WTERM-08: a snapshot is of the session that the web view shows, live
    /// or as history. In every other place of a session, and for another
    /// session, there is none.
    #[test]
    fn wterm_08_a_web_view_gets_a_snapshot_of_what_it_shows_alone() {
        for (view, session, given) in [
            ("live", SESSION, true),
            ("history", SESSION, true),
            ("live", OTHER, false),
            ("placeholder", SESSION, false),
            ("empty", SESSION, false),
        ] {
            let mut shown = shown(view);
            shown.asks([take(session)]);
            let refused = Err(refusal(Code::Unavailable));
            let answer = if given { Ok(()) } else { refused };
            assert_eq!(shown.line.answer(), Some(answer), "{view} {session}");
            assert_eq!(shown.line.snapshot().is_some(), given, "{view} {session}");
        }
    }

    /// WTERM-08: what the library refuses is the answer.
    #[test]
    fn wterm_08_a_refusal_of_the_library_is_the_answer() {
        let mut shown = shown("live");
        shown.played.snapshot = None;
        shown.asks([take(SESSION)]);
        let refused = Err(refusal(Code::NoRoom));
        assert_eq!(shown.line.answer(), Some(refused));
        assert!(shown.line.snapshot().is_none());
        for (refused, said) in [
            (Refused::NoContent, Code::Unavailable),
            (Refused::TooLarge, Code::TooLarge),
            (Refused::NoRoom, Code::NoRoom),
        ] {
            assert_eq!(given(Err(refused)).map(|_| ()), Err(refusal(said)));
        }
    }

    /// WTERM-08: what the library took is given row by row, each with
    /// whether it wraps, and says whether older history was left out.
    #[test]
    fn wterm_08_a_snapshot_of_the_library_is_given_as_it_is() {
        let line = |text: &str, wraps| Line {
            text: text.into(),
            wraps,
        };
        for left_out in [true, false] {
            let lines = vec![line("a long", true), line("row", false)];
            let given = given(Ok(Taken::holding(lines, left_out))).unwrap();
            let rows: Vec<_> = (0..3).map(|index| given.row(index)).collect();
            assert_eq!(rows, [Some(("a long", true)), Some(("row", false)), None]);
            assert_eq!(given.older_omitted(), left_out);
        }
    }

    /// WTERM-08 (#1137): a web view that shows the session no more has no
    /// snapshot of it from then on. One that goes on showing it, also once
    /// it has ended, keeps it.
    #[test]
    fn wterm_08_a_snapshot_goes_when_its_session_is_shown_no_more() {
        for (session, view, kept) in [
            (SESSION, "live", true),
            (SESSION, "history", true),
            (SESSION, "placeholder", false),
            (OTHER, "live", false),
        ] {
            let mut shown = shown("live");
            shown.asks([take(SESSION)]);
            stands(&mut shown, session, view);
            shown.turn();
            assert_eq!(shown.line.snapshot().is_some(), kept, "{session} {view}");
        }
    }

    /// WTERM-08: of the library itself, a web view that selected nothing
    /// gets none, and neither does one whose session has nothing to show.
    #[test]
    fn wterm_08_there_is_no_snapshot_where_there_is_no_content() {
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        line.ask(take(LOCAL));
        stood.turn();
        let refused = || Some(Err(refusal(Code::Unavailable)));
        assert_eq!(line.answer(), refused());
        let holder = stood.stepped.join();
        let copied = |stood: &Stood| stood.stepped.copy_of(holder, 4096).map(|_| ()).unwrap_err();
        assert_eq!(copied(&stood).code, Code::Unavailable);
        line.ask(Ask::Request(Request::Select(LOCAL.to_owned())));
        stood.turn();
        assert_eq!(line.answer(), Some(Ok(())));
        line.ask(take(LOCAL));
        stood.turn();
        assert_eq!(line.answer(), refused());
    }
}
