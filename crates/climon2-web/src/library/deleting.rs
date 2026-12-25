//! A Delete that the user of a web view confirmed (#1373; WSEL-11;
//! resolution #1137). The monitor library deletes the session as it does
//! for a terminal monitor. What is decided here is that it does only what
//! the confirmation showed: the offer that the request names is compared
//! with the one that the library makes now, and the Delete is confirmed in
//! the same call on the one thread that owns the library, with no step of
//! the monitor between the two. A request whose offer is another now, or
//! whose session is being deleted already, is refused and changes nothing.
//!
//! A request without an error says that the Delete began. How it goes on
//! is told by the session's row, which goes when it is done. Each web view
//! that had the session selected then falls to the row now at its place,
//! and takes it from nobody (`climon2_monitor`, `Monitor::fall`).
use super::{
    library::{Action, Choice, HolderId, Offer},
    stepped::{Stepped, refusal},
    viewers::Viewers,
};
use crate::{
    asked::{Answer, Code},
    deleting::{Delete, Offered},
};

impl From<Offer> for Offered {
    fn from(offer: Offer) -> Self {
        match offer {
            Offer::TerminateAndRemove => Self::Terminate,
            Offer::Remove => Self::Remove,
        }
    }
}

impl Stepped {
    /// Begins the Delete `delete`, which the user of the web view with
    /// `holder` confirmed, when it is still what the library offers.
    pub(super) fn deletes(
        &mut self,
        holder: HolderId,
        delete: &Delete,
        views: &Viewers<HolderId>,
    ) -> Answer {
        let id = self.listed(&delete.session).ok_or(refusal(Code::Gone))?;
        if self.monitor.offer(&id).map(Offered::from) != Some(delete.offer) {
            return Err(refusal(Code::Conflict));
        }
        let events = self.acts(holder, Action::Choose(Choice::Delete(id)), views);
        self.hears(events);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    // WSEL-11 of the web monitor acceptance documents, in the crate:
    // against the monitor library itself on a home of the test's own, whose
    // one session has a daemon that cannot be reached, and against one that
    // the test plays. That a program ends, and that a selection falls to a
    // neighbour, is proved at the Web layer
    // (`climon2-e2e/tests/web_delete.rs`). Each expectation is written from
    // that row and from resolution #1137.
    use super::super::{
        reference,
        stepped::tests::Stood,
        tests::LOCAL,
        viewers::{
            Standing,
            tests::{OTHER, SESSION, Shown, controlled},
        },
    };
    use super::*;
    use crate::{
        asked::Refusal,
        showing::{Ask, Line, Listed, Request, tests::VIEWED},
    };

    fn delete(session: &str, offer: Offered) -> Ask {
        Ask::Request(Request::Listed(Listed::Delete(Delete {
            session: session.to_owned(),
            offer,
        })))
    }

    /// What `line` is answered when it asks for that Delete.
    fn deletes(stood: &mut Stood, line: &Line, session: &str, offer: Offered) -> Answer {
        line.ask(delete(session, offer));
        stood.turn();
        line.answer().expect("one answer")
    }

    fn refused(code: Code) -> Answer {
        Err(Refusal { code, text: None })
    }

    /// WSEL-11: a Delete is begun when it names what is offered now, for a
    /// session that the web view did not select too. Any other is refused
    /// and changes nothing: another offer, a session that is not listed,
    /// and one that is being deleted already, so that a second request
    /// begins nothing.
    #[test]
    fn wsel_11_a_delete_is_refused_when_its_offer_is_another_now() {
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        let row = |stood: &Stood| {
            let monitor = &stood.stepped.monitor;
            let row = monitor.rows().into_iter().next().expect("it is listed");
            assert_eq!(reference(&row.id), LOCAL);
            (row.status, monitor.offer(&row.id))
        };
        let before = row(&stood);
        assert_eq!(before.1, Some(Offer::TerminateAndRemove));
        let conflict = refused(Code::Conflict);
        assert_eq!(deletes(&mut stood, &line, LOCAL, Offered::Remove), conflict);
        assert_eq!(row(&stood), before, "nothing changed");
        let nowhere = deletes(&mut stood, &line, "0000", Offered::Terminate);
        assert_eq!(nowhere, refused(Code::Gone));
        assert_eq!(row(&stood), before);

        let begun = deletes(&mut stood, &line, LOCAL, Offered::Terminate);
        assert_eq!(begun, Ok(()));
        let monitor = &stood.stepped.monitor;
        for row in monitor.rows() {
            assert_eq!(monitor.offer(&row.id), None, "it is under way");
        }
        for offer in [Offered::Terminate, Offered::Remove] {
            let again = deletes(&mut stood, &line, LOCAL, offer);
            assert!(again.is_err(), "it is not begun twice");
        }
    }

    /// WSEL-11: what a web view is refused names what the row offers, each
    /// by its own word.
    #[test]
    fn wsel_11_each_offer_has_its_word() {
        for (offer, word, offered) in [
            (Offer::TerminateAndRemove, "terminate", Offered::Terminate),
            (Offer::Remove, "remove", Offered::Remove),
        ] {
            assert_eq!(Offered::from(offer), offered);
            assert_eq!(serde_json::json!(offered), word);
        }
    }

    /// WSEL-11: a web view chose a session that was not connected yet, and
    /// the session is deleted. Its selection falls to another, which shows
    /// the placeholder. That one is not taken by the choice, which was made
    /// for the session that is gone.
    #[test]
    fn wsel_11_a_choice_that_waited_takes_no_neighbour_once_its_session_is_deleted() {
        let stands = |session: &str, view: &'static str, control| Standing {
            view,
            control,
            period: None,
            ..controlled(session, (1, 1))
        };
        for (chosen, asked) in [(SESSION, &[][..]), (OTHER, &["take 1"][..])] {
            let mut shown = Shown::new();
            shown.played.stands.insert(1, stands(chosen, "empty", None));
            let select = Ask::Request(Request::Select(chosen.to_owned()));
            assert_eq!(shown.asks([select]), [format!("select 1 {chosen}")]);
            let placeholder = stands(OTHER, "placeholder", Some("not_controlling"));
            shown.played.steps.push((1, placeholder));
            shown.turn();
            assert_eq!(shown.played.asked(), asked, "{chosen} was chosen");
        }
    }
}
