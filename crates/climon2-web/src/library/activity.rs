//! What the web views did with the sessions, for the record (#1429;
//! resolution #1132, item 3; resolution #1263, item 29): a session shown,
//! taken between web views, control gained and lost, a Kill or a Delete
//! that a user confirmed, and a clipboard copy handed over.
//!
//! The monitor library decides what becomes of a session. This module
//! compares how each of its holders stands at the end of a turn with how
//! it stood at the end of the turn before, and leaves each difference for
//! the loop to record (`showing::acted`):
//!
//! - A holder that shows a session, or what was kept of it, which it did
//!   not show before: shown.
//! - A holder for which this web monitor controls a session that it did
//!   not control before: control gained. When another holder lost control
//!   of the same session in the same turn, the two are one record: taken,
//!   which names both paired browsers.
//! - A holder that no longer controls the session it controlled, or is
//!   gone: control lost.
//!
//! A holder is compared, not a web view. A web view whose connection was
//! lost keeps its holder for its grace, and a page that is back in time
//! is the holder it was (`grace`, `resuming`), so neither is a loss
//! followed by a gain: the session never changed hands.
//!
//! A record names a session by its session reference, as the library
//! gives it, and never by a browser's own text.
use super::viewers::{Standing, Viewers};
use crate::{
    asked::{Answer, Code},
    deleting::{Delete, Offered},
    linking::Who,
    showing::{Activity, Exchange, Viewing, What},
};

/// How a holder stands towards a session, as far as it is recorded.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Stand {
    session: Option<String>,
    /// It shows the session or what was kept of it.
    shows: bool,
    /// This web monitor controls the session for it.
    controls: bool,
}

/// The views of `selection` that show something of a session.
const SHOWS: [&str; 2] = ["live", "history"];

impl Stand {
    pub(super) fn of(standing: &Standing) -> Self {
        Self {
            session: standing.session.clone(),
            shows: SHOWS.contains(&standing.view),
            controls: standing.control == Some("controlling"),
        }
    }

    /// The session it shows, if it shows one.
    fn shown(&self) -> Option<&str> {
        self.session.as_deref().filter(|_| self.shows)
    }

    /// The session that is controlled for it, if one is.
    fn controlled(&self) -> Option<&str> {
        self.session.as_deref().filter(|_| self.controls)
    }
}

/// How one holder stood at the end of a turn, and whose web view it was.
pub(super) type Stood<H> = (H, Who, Stand);

/// How `holder` stands among `all`: towards no session when it is not
/// there.
fn stand<H: Copy + Eq>(all: &[Stood<H>], holder: H) -> Stand {
    let found = all.iter().find(|(of, ..)| *of == holder);
    found.map(|(.., stand)| stand.clone()).unwrap_or_default()
}

/// Each control that a holder of `before` has no longer in `now`: whose
/// web view it was, and the session.
fn lost<H: Copy + Eq>(before: &[Stood<H>], now: &[Stood<H>]) -> Vec<(Who, Option<String>)> {
    let lost = before.iter().filter(|(holder, _, stood)| {
        let controlled = stood.controlled();
        controlled.is_some() && controlled != stand(now, *holder).controlled()
    });
    lost.map(|(_, by, stood)| (by.clone(), stood.session.clone()))
        .collect()
}

/// What the holder that `stands` so in `now`, and stood as `stood` before,
/// shows and controls anew. A control that is among `lost` was taken from
/// the web view that lost it, which is then lost no longer.
fn gained(
    (by, stands): (&Who, &Stand),
    stood: &Stand,
    lost: &mut Vec<(Who, Option<String>)>,
) -> Vec<Activity> {
    let did = |what| Activity {
        by: by.clone(),
        session: stands.session.clone(),
        what,
    };
    let mut gained = Vec::new();
    if stands.shows && stands.shown() != stood.shown() {
        gained.push(did(What::Shown));
    }
    if stands.controls && stands.controlled() != stood.controlled() {
        let from = lost
            .iter()
            .position(|(_, session)| *session == stands.session);
        let from = from.map(|at| lost.remove(at).0);
        gained.push(did(from.map_or(What::Gained, What::Taken)));
    }
    gained
}

/// What the holders did between `before` and `now`: each control that was
/// lost and not taken by another, then what each holder shows and
/// controls anew, in the order of `now`.
fn changes<H: Copy + Eq>(before: &[Stood<H>], now: &[Stood<H>]) -> Vec<Activity> {
    let mut lost = lost(before, now);
    let mut anew = Vec::new();
    for (holder, by, stands) in now {
        anew.extend(gained((by, stands), &stand(before, *holder), &mut lost));
    }
    let lost = lost.into_iter().map(|(by, session)| Activity {
        by,
        session,
        what: What::Lost,
    });
    lost.chain(anew).collect()
}

impl<H: Copy + Eq> Viewers<H> {
    /// The end of a turn: what the holders did with the sessions since
    /// the turn before is left on `exchange`. A web view that the loop
    /// has not named yet stands as it did until it is named, so what it
    /// did is recorded then.
    pub(super) fn notes(&mut self, exchange: &Exchange) {
        let now = self.stands(exchange);
        let before = std::mem::replace(&mut self.stood, now);
        for activity in changes(&before, &self.stood) {
            exchange.acted(activity);
        }
    }

    /// How each holder stands now, and whose web view it is.
    fn stands(&self, exchange: &Exchange) -> Vec<Stood<H>> {
        let stands = |(view, viewer): (&Viewing, &super::viewers::Viewer<H>)| {
            let holder = viewer.holder;
            let named = exchange.by(*view);
            let named = named.map(|by| (holder, by, viewer.stands.clone()));
            let before = self.stood.iter().find(|(of, ..)| *of == holder);
            named.or_else(|| before.cloned())
        };
        self.views.iter().filter_map(stands).collect()
    }

    /// The user of the web view `view` confirmed `delete`, which the
    /// library answered with `answer`. A session that is not in the list
    /// is not named: what the request names is the browser's own text.
    pub(super) fn asked_delete(
        view: Viewing,
        delete: &Delete,
        answer: &Answer,
        exchange: &Exchange,
    ) {
        let refused = answer.as_ref().err().map(|refusal| refusal.code);
        let listed = refused != Some(Code::Gone);
        let kill = delete.offer == Offered::Terminate;
        Self::did(
            view,
            listed.then(|| delete.session.clone()),
            What::Asked { kill, refused },
            exchange,
        );
    }

    /// The web view `view` did `what` with `session`, when the loop said
    /// whose web view it is.
    pub(super) fn did(view: Viewing, session: Option<String>, what: What, exchange: &Exchange) {
        if let Some(by) = exchange.by(view) {
            exchange.acted(Activity { by, session, what });
        }
    }
}

#[cfg(test)]
mod tests {
    // WLOG-02 of the web monitor acceptance documents, in the crate,
    // against a monitor library that the test plays. Each expectation is
    // written from that row, from resolution #1132 (items 3 and 9) and
    // from resolution #1263 (item 29). That real sessions are recorded so
    // is proved at the Web layer (`climon2-e2e/tests/web_records.rs`).
    use super::super::viewers::tests::{OTHER, SESSION, SIZE, Shown, controlled, restored};
    use super::*;
    use crate::{
        asked::Refusal,
        linking::tests::who,
        showing::{Ask, Drew, Line, Listed, Request, coming_tests::page, tests::VIEWED},
        supplied::Supplied,
    };

    fn desk() -> Who {
        Who {
            id: "77aa01ff".to_owned(),
            name: Supplied::new("Desk"),
        }
    }

    fn did(by: Who, session: &str, what: What) -> Activity {
        Activity {
            by,
            session: Some(session.to_owned()),
            what,
        }
    }

    /// The take control screen of `session`.
    fn elsewhere(session: &str) -> Standing {
        Standing {
            session: Some(session.to_owned()),
            view: "placeholder",
            control: Some("not_controlling"),
            message: Some("This session is being viewed elsewhere.".to_owned()),
            period: None,
            restoring: false,
        }
    }

    /// What was kept of `session`, which ended.
    fn kept(session: &str) -> Standing {
        Standing {
            session: Some(session.to_owned()),
            view: "history",
            control: Some("history"),
            message: Some("Ended".to_owned()),
            period: None,
            restoring: false,
        }
    }

    /// The web view of "Phone", the library's holder 1, which controls
    /// [`SESSION`]. What that came to is read.
    fn phone() -> Shown {
        let mut shown = Shown::new();
        shown.line.is_of(who());
        shown.played.stands.insert(1, controlled(SESSION, (1, 1)));
        shown.played.restores.insert(1, restored(SIZE, b"restored"));
        shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]);
        let came = [
            did(who(), SESSION, What::Shown),
            did(who(), SESSION, What::Gained),
        ];
        assert_eq!(shown.exchange.acts(), came);
        shown
    }

    /// A second web view of `shown`, of "Desk": the library's holder 2.
    fn second(shown: &mut Shown) -> Line {
        let line = shown.exchange.line(VIEWED);
        line.is_of(desk());
        shown.turn();
        line
    }

    /// WLOG-02 (D3): a session that a web view shows, and that this web
    /// monitor controls for it, is recorded as shown and as control
    /// gained, once: a turn in which nothing changes records nothing.
    /// While the session is acquired or restored, neither is.
    #[test]
    fn wlog_02_a_session_shown_and_controlled_is_recorded_once() {
        let mut shown = Shown::new();
        shown.line.is_of(who());
        let acquiring = Standing {
            control: Some("acquiring"),
            period: None,
            ..controlled(SESSION, (1, 1))
        };
        shown.played.stands.insert(1, acquiring);
        shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]);
        assert_eq!(shown.exchange.acts(), [did(who(), SESSION, What::Shown)]);
        shown.played.stands.insert(1, controlled(SESSION, (1, 1)));
        shown.turn();
        assert_eq!(shown.exchange.acts(), [did(who(), SESSION, What::Gained)]);
        shown.turn();
        shown.asks([Ask::Drew(Drew::Whole(1))]);
        assert_eq!(shown.exchange.acts(), []);
    }

    /// WLOG-02 (D3): a session that passes from one web view to another
    /// is one record, which names the browser that took it and the one
    /// it was taken from. The web view that has the take control screen
    /// shows nothing of the session, so it is not recorded as shown.
    #[test]
    fn wlog_02_a_session_taken_between_web_views_is_one_record_of_both() {
        let mut shown = phone();
        let second = second(&mut shown);
        second.ask(Ask::Request(Request::Select(SESSION.to_owned())));
        let pass = vec![(1, elsewhere(SESSION)), (2, controlled(SESSION, (1, 1)))];
        shown.played.passes.push_back(pass);
        shown.turn();
        let taken = [
            did(desk(), SESSION, What::Shown),
            did(desk(), SESSION, What::Taken(who())),
        ];
        assert_eq!(shown.exchange.acts(), taken);
        // And back, by the take control screen's button.
        let pass = vec![(2, elsewhere(SESSION)), (1, controlled(SESSION, (1, 2)))];
        shown.played.passes.push_back(pass);
        let take = Request::OfSelected(crate::showing::Act::TakeControl, SESSION.to_owned());
        shown.asks([Ask::Request(take)]);
        let back = [
            did(who(), SESSION, What::Shown),
            did(who(), SESSION, What::Taken(desk())),
        ];
        assert_eq!(shown.exchange.acts(), back);
    }

    /// WLOG-02 (D3): control that is lost to no web view, as when another
    /// client takes the session, is recorded as lost. So is the control
    /// of a web view that chooses another session, before what it shows
    /// and controls then.
    #[test]
    fn wlog_02_control_that_no_web_view_took_is_recorded_as_lost() {
        let mut shown = phone();
        shown.played.stands.insert(1, elsewhere(SESSION));
        shown.turn();
        assert_eq!(shown.exchange.acts(), [did(who(), SESSION, What::Lost)]);

        let mut shown = phone();
        shown.played.stands.insert(1, controlled(OTHER, (1, 1)));
        shown.asks([Ask::Request(Request::Select(OTHER.to_owned()))]);
        let chose = [
            did(who(), SESSION, What::Lost),
            did(who(), OTHER, What::Shown),
            did(who(), OTHER, What::Gained),
        ];
        assert_eq!(shown.exchange.acts(), chose);
    }

    /// WLOG-02 (D3): what was kept of a session that ended is shown, and
    /// nothing is controlled for it. A session that ends while it is
    /// controlled is control lost, and it was shown already.
    #[test]
    fn wlog_02_what_was_kept_of_a_session_is_shown_and_not_controlled() {
        let mut shown = Shown::new();
        shown.line.is_of(who());
        shown.played.stands.insert(1, kept(SESSION));
        shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]);
        assert_eq!(shown.exchange.acts(), [did(who(), SESSION, What::Shown)]);

        let mut shown = phone();
        shown.played.stands.insert(1, kept(SESSION));
        shown.turn();
        assert_eq!(shown.exchange.acts(), [did(who(), SESSION, What::Lost)]);
    }

    /// WLOG-02 (D3): a web view that is gone controls its session no
    /// longer. One whose connection was lost keeps it for its grace, and
    /// a page that is back in time is the holder it was: nothing is
    /// recorded of either, as the session never changed hands. When the
    /// grace ends without the page, control is lost.
    #[test]
    fn wlog_02_a_web_view_that_is_gone_lost_control_and_one_in_its_grace_did_not() {
        let Shown {
            mut played,
            mut views,
            exchange,
            line,
        } = phone();
        drop(line);
        views.turn(&mut played, &exchange);
        assert_eq!(exchange.acts(), [did(who(), SESSION, What::Lost)]);

        let mut shown = phone();
        shown.asks([Ask::Page(page("a"))]);
        shown.line.lingers();
        shown.turn();
        assert_eq!(shown.exchange.acts(), [], "its grace");
        let back = shown.exchange.line(VIEWED);
        back.is_of(who());
        back.ask(Ask::Page(page("a")));
        back.returns(SESSION);
        shown.turn();
        assert_eq!(shown.views.views.len(), 1, "the page is the holder it was");
        assert_eq!(shown.exchange.acts(), [], "the session never changed hands");
        back.lingers();
        shown.turn();
        assert_eq!(shown.exchange.acts(), []);
        drop(back);
        shown.turn();
        assert_eq!(shown.exchange.acts(), [did(who(), SESSION, What::Lost)]);
    }

    /// A web view that the loop has not named yet is recorded once it is,
    /// and no sooner: no record is without its browser.
    #[test]
    fn wlog_02_what_a_web_view_did_is_recorded_once_its_browser_is_known() {
        let mut shown = Shown::new();
        shown.played.stands.insert(1, controlled(SESSION, (1, 1)));
        shown.asks([Ask::Request(Request::Select(SESSION.to_owned()))]);
        assert_eq!(shown.exchange.acts(), []);
        shown.line.is_of(desk());
        shown.turn();
        let came = [
            did(desk(), SESSION, What::Shown),
            did(desk(), SESSION, What::Gained),
        ];
        assert_eq!(shown.exchange.acts(), came);
    }

    /// WLOG-02 (D3): a Kill and a Delete that a user confirmed are each
    /// recorded as asked, with why it was refused when it was. A request
    /// for a session that is not in the list names none: its text is the
    /// browser's own.
    #[test]
    fn wlog_02_a_kill_and_a_delete_are_recorded_as_they_were_asked() {
        let asked = |offer, session: &str, refused: Option<Code>| {
            let mut shown = phone();
            let session = session.to_owned();
            shown.played.refuses = refused;
            let delete = Listed::Delete(Delete { session, offer });
            let asked = shown.asks([Ask::Request(Request::Listed(delete))]);
            assert_eq!(asked.len(), 1, "{asked:?}");
            shown.exchange.acts()
        };
        let what = |kill, refused| What::Asked { kill, refused };
        assert_eq!(
            asked(Offered::Terminate, SESSION, None),
            [did(who(), SESSION, what(true, None))]
        );
        assert_eq!(
            asked(Offered::Remove, OTHER, Some(Code::Conflict)),
            [did(who(), OTHER, what(false, Some(Code::Conflict)))]
        );
        let unlisted = Activity {
            by: who(),
            session: None,
            what: what(true, Some(Code::Gone)),
        };
        let gone = asked(Offered::Terminate, "secret text", Some(Code::Gone));
        assert_eq!(gone, [unlisted]);
    }

    /// CL29: a clipboard copy that is handed to a web view is recorded
    /// with its session and its size, and nothing of the copy. One that
    /// is refused, or is not text, is handed to nobody and not recorded.
    #[test]
    fn a_clipboard_copy_that_is_handed_over_is_recorded_with_its_size() {
        let pull = |id, session: &str| {
            let session = session.to_owned();
            Ask::Request(Request::Listed(Listed::Pull { id, session }))
        };
        let mut shown = phone();
        shown.asks([pull(3, OTHER)]);
        assert_eq!(shown.exchange.acts(), [], "it is being fetched");
        shown.played.pulled = Some(Ok("a copy".as_bytes().into()));
        shown.turn();
        assert_eq!(shown.exchange.acts(), [did(who(), OTHER, What::Pulled(6))]);

        shown.asks([pull(4, OTHER)]);
        shown.played.pulled = Some(Ok(b"caf\xe9".as_slice().into()));
        shown.turn();
        shown.played.refuses = Some(Code::Unreachable);
        shown.asks([pull(5, OTHER)]);
        shown.asks([pull(6, OTHER)]);
        shown.played.pulled = Some(Err(Refusal {
            code: Code::NoCopy,
            text: None,
        }));
        shown.turn();
        assert_eq!(shown.exchange.acts(), []);
    }

    /// A copy that ends for a web view whose connection was lost is
    /// dropped, and so not recorded.
    #[test]
    fn a_clipboard_copy_for_a_web_view_that_is_away_is_not_recorded() {
        let mut shown = phone();
        let session = OTHER.to_owned();
        shown.asks([Ask::Request(Request::Listed(Listed::Pull {
            id: 3,
            session,
        }))]);
        shown.line.lingers();
        shown.played.pulled = Some(Ok("a copy".as_bytes().into()));
        shown.turn();
        assert_eq!(shown.exchange.acts(), []);
        assert_eq!(shown.exchange.copies(), 0);
    }
}
