//! A session's clipboard copy, fetched for the one web view that asked
//! (#1411; ADR 0023; resolution #1263, items 13, 14, 16, 17, 22 and 24 to
//! 26).
//!
//! The session's daemon holds the copy. Nothing of it comes here before a
//! web view's `clipboard_pull`, which is the monitor library's copy
//! command for the session that the request names: any listed session,
//! whether the web view shows it or not. The library fetches one copy at a
//! time, and the newest request wins, so this module keeps the one web
//! view whose request the fetch is for:
//!
//! - A request abandons the fetch that another web view waits for, and the
//!   copy that another is still being sent. Each of those is told so, and
//!   nothing of the copy stays.
//! - A second request for the session whose copy is being fetched is
//!   served by that fetch: the library asks the session once.
//! - When the fetch ends, the whole copy is checked to be text and left
//!   for that web view alone, or it is told why there is none. A copy that
//!   is not valid UTF-8 is refused as it is and never changed.
//! - A copy that ends for a web view which is gone, or whose connection
//!   was lost, is dropped where it arrives.
//!
//! How large a copy may be, and what its session's daemon may be asked, is
//! the library's to hold (`climon2_monitor`, `clipboard`): it refuses a
//! copy over `monitor.limits.payload.clipboard_kib` from the size that was
//! announced, without asking for it, and again from what arrives.
use super::{
    library::{Uncopied, View},
    reference,
    stepped::refusal,
    viewers::{Sessions, Viewers},
};
use crate::{
    asked::{Code, Refusal},
    copy::Text,
    showing::{Exchange, Viewing, What},
};
use std::sync::Arc;

/// What the web monitor says of a copy that is not valid UTF-8.
const NOT_TEXT: &str = "This copy is not text a browser can take";

/// What the library's fetch of a copy came to: the whole copy as its
/// session holds it, or why there is none.
pub(super) type Fetched = Result<Box<[u8]>, Refusal>;

/// The web view that the library's fetch is for, and the number of its
/// request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Puller {
    view: Viewing,
    id: u64,
    /// The session reference that the request names.
    session: String,
}

/// Why the library handed no copy over, as the protocol says it.
pub(super) fn code(why: Uncopied) -> Code {
    let known = CODES.iter().find(|(known, _)| *known == why);
    known.map_or(Code::NotArrived, |(_, code)| *code)
}

/// The code of each ending that is not [`Uncopied::Lost`].
const CODES: [(Uncopied, Code); 4] = [
    (Uncopied::NoCopy, Code::NoCopy),
    (Uncopied::Went, Code::Ended),
    (Uncopied::Unreachable, Code::Unreachable),
    (Uncopied::TooLarge, Code::TooLarge),
];

/// The session among `rows` that a web view's copy command is for: the one
/// with the session reference `pulling`. None while it asks for no copy,
/// and nothing of the rows when that session is not among them.
pub(super) fn highlighted(
    pulling: Option<&str>,
    rows: &[View],
) -> Option<Option<super::library::SessionAt>> {
    let session = pulling?;
    let mut ids = rows.iter().map(|row| &row.id);
    Some(ids.find(|id| reference(id) == session).cloned())
}

/// The copy `bytes` as a web view is sent it, when it is text.
fn text(bytes: Box<[u8]>) -> crate::showing::Pulled {
    let not_text = Refusal {
        code: Code::NotText,
        text: Some(NOT_TEXT.to_owned()),
    };
    Text::of(bytes).map(Arc::new).ok_or(not_text)
}

impl<H: Copy + Eq> Viewers<H> {
    /// The user of the web view `view`, the library's `holder`, asked with
    /// the request `id` for the copy of `session`. The fetch is for this
    /// request from now on.
    pub(super) fn pulls<S: Sessions<Holder = H>>(
        &mut self,
        (view, holder): (Viewing, H),
        (id, session): (u64, String),
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        exchange.pulls(view);
        let puller = Puller {
            view,
            id,
            session: session.clone(),
        };
        let earlier = self.puller.replace(puller);
        if let Some(earlier) = earlier.filter(|earlier| earlier.view != view) {
            exchange.pulled(earlier.view, earlier.id, Err(refusal(Code::Abandoned)));
        }
        self.commands(view, Some(session.clone()));
        let asked = sessions.pull(holder, &session, self);
        self.commands(view, None);
        if let Err(refused) = asked {
            self.puller = None;
            exchange.pulled(view, id, Err(refused));
        }
        self.fetched(sessions, exchange);
    }

    /// The copy command of the web view `view` is for `session` from now
    /// on, or for no session.
    fn commands(&mut self, view: Viewing, session: Option<String>) {
        if let Some(viewer) = self.views.get_mut(&view) {
            viewer.pulling = session;
        }
    }

    /// What the library's fetch came to, if it ended, is left on
    /// `exchange` for the web view that it is for.
    pub(super) fn fetched<S: Sessions<Holder = H>>(
        &mut self,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        let Some(fetched) = sessions.pulled() else {
            return;
        };
        if let Some(Puller { view, id, session }) = self.puller.take() {
            let size = fetched.as_ref().map(|bytes| bytes.len());
            let size = size.unwrap_or_default();
            let copy = fetched.and_then(text);
            let whole = copy.is_ok();
            // What is handed over is recorded, and nothing of the copy.
            if exchange.pulled(view, id, copy) && whole {
                Self::did(view, Some(session), What::Pulled(size), exchange);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    // WCLIP-01 to WCLIP-06 and WCLIP-08 of the web monitor acceptance
    // documents, in the crate, against a monitor library that the test
    // plays. That real sessions' copies are fetched is proved at the Web
    // layer (`climon2-e2e/tests/web_clipboard.rs`). Each expectation is
    // written from those rows, from ADR 0023 and from resolution #1263.
    use super::super::{
        stepped::tests::Stood,
        tests::LOCAL,
        viewers::tests::{OTHER, SESSION, Shown},
    };
    use super::*;
    use crate::{
        copy::tests::copy,
        showing::{Ask, Line, Listed, Request, tests::VIEWED},
    };

    fn pull(id: u64, session: &str) -> Ask {
        let session = session.to_owned();
        Ask::Request(Request::Listed(Listed::Pull { id, session }))
    }

    fn refused(code: Code) -> Refusal {
        Refusal { code, text: None }
    }

    /// A second web view of `shown`, which the library knows as its
    /// holder 2.
    fn second(shown: &mut Shown) -> Line {
        let line = shown.exchange.line(VIEWED);
        shown.turn();
        shown.played.asked();
        line
    }

    /// WCLIP-01 (CL14, CL24): nothing is fetched before a web view asks.
    /// Its request is the library's copy command for the session it names,
    /// which it need not show, and only while the command runs. The whole
    /// copy is then there for that web view, and for no other.
    #[test]
    fn wclip_01_a_copy_is_fetched_for_the_web_view_that_asks_and_no_other() {
        let mut shown = Shown::new();
        let other = second(&mut shown);
        assert_eq!(shown.asks([]), [] as [&str; 0], "nothing is fetched");
        assert_eq!(
            shown.asks([pull(3, OTHER)]),
            [format!("pull 1 {OTHER}: {OTHER}")]
        );
        let pulling = |shown: &Shown| {
            let viewers = shown.views.views.values();
            viewers.filter(|viewer| viewer.pulling.is_some()).count()
        };
        assert_eq!(pulling(&shown), 0, "the command is over");
        assert_eq!(shown.line.pulled(3), None, "it is being fetched");
        assert_eq!(shown.line.answer(), None, "it has no other answer");

        shown.played.pulled = Some(Ok("a copy".as_bytes().into()));
        shown.turn();
        assert_eq!(other.pulled(3), None);
        assert_eq!(shown.exchange.copies(), 1);
        assert_eq!(shown.line.pulled(3), Some(Ok(copy("a copy"))));
        assert_eq!(shown.played.asked(), [] as [&str; 0]);
    }

    /// WCLIP-05 (CL25): a copy that is not valid UTF-8 is refused with the
    /// web monitor's words for it, and nothing of it is kept.
    #[test]
    fn wclip_05_a_copy_that_is_not_text_is_refused_and_not_kept() {
        let mut shown = Shown::new();
        shown.asks([pull(3, SESSION)]);
        shown.played.pulled = Some(Ok(b"caf\xe9".as_slice().into()));
        shown.turn();
        let not_text = Refusal {
            code: Code::NotText,
            text: Some("This copy is not text a browser can take".to_owned()),
        };
        assert_eq!(shown.exchange.copies(), 0);
        assert_eq!(shown.line.pulled(3), Some(Err(not_text)));
    }

    /// WCLIP-06 (CL16): what the library says of a fetch that gave no copy
    /// is the request's answer, at once when the library knows it at once
    /// and later when it ends later. A session that is not listed is gone.
    #[test]
    fn wclip_06_why_there_is_no_copy_is_the_answer() {
        let said = |code| Refusal {
            code,
            text: Some("the library's words".to_owned()),
        };
        let mut shown = Shown::new();
        shown.played.pulled = Some(Err(said(Code::NoCopy)));
        shown.asks([pull(3, SESSION)]);
        assert_eq!(shown.line.pulled(3), Some(Err(said(Code::NoCopy))));
        assert_eq!(shown.views.puller, None);

        shown.asks([pull(4, SESSION)]);
        assert_eq!(shown.line.pulled(4), None);
        shown.played.pulled = Some(Err(said(Code::NotArrived)));
        shown.turn();
        assert_eq!(shown.line.pulled(4), Some(Err(said(Code::NotArrived))));

        shown.played.refuses = Some(Code::Gone);
        shown.asks([pull(5, "0000")]);
        assert_eq!(shown.line.pulled(5), Some(Err(refused(Code::Gone))));
        assert_eq!(shown.views.puller, None);
        // What ends later is for nobody.
        shown.played.pulled = Some(Ok("late".as_bytes().into()));
        shown.turn();
        assert_eq!(shown.exchange.copies(), 0);
        assert_eq!(shown.line.pulled(5), None);
    }

    /// WCLIP-04 (CL13, CL26): a fetch for another web view abandons the
    /// one before it, whose web view is told so, whether its copy was
    /// still being fetched or still being sent. Nothing of that copy
    /// stays, and the later web view gets the copy that then arrives.
    #[test]
    fn wclip_04_a_later_fetch_in_another_web_view_abandons_the_earlier() {
        // While it is fetched.
        let mut shown = Shown::new();
        let other = second(&mut shown);
        shown.asks([pull(3, SESSION)]);
        other.ask(pull(8, OTHER));
        shown.turn();
        assert_eq!(shown.played.asked(), [format!("pull 2 {OTHER}: {OTHER}")]);
        assert_eq!(shown.line.pulled(3), Some(Err(refused(Code::Abandoned))));
        shown.played.pulled = Some(Ok("the later".as_bytes().into()));
        shown.turn();
        assert_eq!(shown.line.pulled(3), None);
        assert_eq!(other.pulled(8), Some(Ok(copy("the later"))));

        // While it is sent: the same session, too.
        shown.asks([pull(4, OTHER)]);
        assert_eq!(other.pulled(8), Some(Err(refused(Code::Abandoned))));
        assert_eq!(shown.exchange.copies(), 0);
        shown.played.pulled = Some(Ok("again".as_bytes().into()));
        shown.turn();
        assert_eq!(shown.line.pulled(4), Some(Ok(copy("again"))));
        assert_eq!(other.pulled(8), None);
    }

    /// WCLIP-04 (CL13): a later request of the same web view takes the
    /// place of its earlier one, and is told nothing of that one here: the
    /// loop has answered it. A copy of the earlier one that was still
    /// being sent is dropped. The copy that arrives is the later
    /// request's, on whichever session.
    #[test]
    fn wclip_04_a_later_request_of_the_same_web_view_takes_the_place_of_its_earlier() {
        for later in [SESSION, OTHER] {
            let mut shown = Shown::new();
            shown.asks([pull(3, SESSION)]);
            let asked = shown.asks([pull(4, later)]);
            assert_eq!(asked, [format!("pull 1 {later}: {later}")]);
            assert_eq!(shown.line.pulled(3), None, "{later}");
            shown.played.pulled = Some(Ok("a copy".as_bytes().into()));
            shown.turn();
            assert_eq!(shown.line.pulled(4), Some(Ok(copy("a copy"))), "{later}");

            shown.asks([pull(5, later)]);
            assert_eq!(shown.exchange.copies(), 0, "{later}");
            assert_eq!(shown.line.pulled(4), None, "{later}");
        }
    }

    /// WCLIP-08 (CL28): the copy that arrives for a web view whose
    /// connection was lost is dropped, and one that comes back is left
    /// nothing of it.
    #[test]
    fn wclip_08_a_copy_for_a_lost_connection_is_dropped() {
        let mut shown = Shown::new();
        shown.asks([pull(3, SESSION)]);
        shown.line.lingers();
        shown.played.pulled = Some(Ok("too late".as_bytes().into()));
        shown.turn();
        assert_eq!(shown.exchange.copies(), 0);
        assert_eq!(shown.line.pulled(3), None);
        assert_eq!(shown.views.puller, None, "the fetch is over");
    }

    /// Each ending of the library has its own code of the protocol.
    #[test]
    fn wclip_06_each_ending_of_the_library_has_its_own_code() {
        let codes = [
            (Uncopied::NoCopy, Code::NoCopy),
            (Uncopied::Went, Code::Ended),
            (Uncopied::Unreachable, Code::Unreachable),
            (Uncopied::Lost, Code::NotArrived),
            (Uncopied::TooLarge, Code::TooLarge),
        ];
        for (why, said) in codes {
            assert_eq!(code(why), said);
        }
    }

    /// WCLIP-01 (CL24), with the library itself: the copy command is for
    /// the session that the request names, and for no session while no
    /// request is made. WCLIP-06: a session that cannot be reached says so
    /// in the library's words, without being asked, and one that is not
    /// listed is gone.
    #[test]
    fn wclip_06_the_library_is_asked_for_the_session_that_the_request_names() {
        let mut stood = Stood::new();
        let line = stood.exchange.line(VIEWED);
        stood.turn();
        let rows = stood.stepped.monitor.rows();
        assert_eq!(highlighted(None, &rows), None);
        assert_eq!(highlighted(Some("0000"), &rows), Some(None));
        let listed = Some(Some(rows[0].id.clone()));
        assert_eq!(highlighted(Some(LOCAL), &rows), listed);

        line.ask(pull(3, LOCAL));
        stood.turn();
        let unreachable = Refusal {
            code: Code::Unreachable,
            text: Some("Cannot reach the session".to_owned()),
        };
        assert_eq!(line.pulled(3), Some(Err(unreachable)));
        line.ask(pull(4, "0000"));
        stood.turn();
        assert_eq!(line.pulled(4), Some(Err(refused(Code::Gone))));
        assert_eq!(stood.exchange.copies(), 0);
    }

    /// WCLIP-01, with the library itself: the copy that the library hands
    /// over is the fetch's, whole and once. WCLIP-06: a fetch whose
    /// session is listed no longer is over, and says that it is gone.
    #[test]
    fn wclip_06_a_fetch_ends_once_with_its_copy_or_with_its_session() {
        use super::super::library::Event;
        let mut stood = Stood::new();
        assert_eq!(stood.stepped.pulled(), None);
        let copied: Box<[u8]> = b"\xffas it is".as_slice().into();
        stood
            .stepped
            .hears(vec![Event::Bell, Event::Clipboard(copied.clone())]);
        assert_eq!(stood.stepped.pulled(), Some(Ok(copied)));
        assert_eq!(stood.stepped.pulled(), None);

        let listed = stood.stepped.monitor.rows()[0].id.clone();
        stood.stepped.pulling = Some(listed);
        assert_eq!(stood.stepped.pulled(), None, "its session is listed");
        let mut unlisted = stood.stepped.monitor.rows()[0].id.clone();
        unlisted.id = "0d5c0000-0000-4000-8000-000000000002".parse().unwrap();
        stood.stepped.pulling = Some(unlisted);
        assert_eq!(stood.stepped.pulled(), Some(Err(refused(Code::Gone))));
        assert_eq!(stood.stepped.pulled(), None, "once");
    }
}
