//! The session that a paired browser showed last (#1370; resolution #239,
//! item 5): the web monitor remembers it with the pairing
//! ([`crate::browsers`]), and a page that its user opens or reloads goes
//! there.
//!
//! - What is remembered is what a user did: the last session that a web
//!   view of the browser selected, or took control of, by its user's act.
//!   A session that comes to a web view by itself, when another one lets
//!   go of it, changes nothing: the user is where they chose to be. So
//!   does a request that was refused.
//! - It is saved before the web view is told that it has the session, so
//!   a page that is opened after that goes there, also with a web monitor
//!   that was started since. One that cannot be saved is recorded, without
//!   the session, and the choice stands.
//! - Only a `hello` that says that the user opened the page brings it
//!   back. Whether the session is still there, and who it may be taken
//!   from, is judged where the sessions are (`library::opening`).
use super::{Member, News, Revoking};
use crate::{
    browsers::{self, Paired},
    hello::Hello,
    records,
    showing::{Ask, Line},
};

impl Revoking {
    /// `paired` showed the session `chosen` last, if there is one.
    pub(super) fn remembers(&self, paired: &Paired, chosen: Option<String>) {
        let saved = chosen.map(|session| browsers::shows(&self.folder, paired, &session));
        if let Some(Err(error)) = saved {
            records::last_shown_not_saved(&error);
        }
    }
}

/// The web view of `browser` with the line `line` said `hello` in the turn
/// of `news`. When its user opened the page, the page goes to the session
/// that its browser showed last. With none, or while the file cannot be
/// read, it goes nowhere.
pub(super) fn opens(hello: &Hello, line: &Line, browser: &Member, news: &News<'_>) {
    let last = || browsers::last_shown(&news.revoking.folder, &browser.paired);
    let session = hello.by_user().then(last);
    let session = session.and_then(Result::ok).flatten();
    session
        .into_iter()
        .for_each(|session| line.ask(Ask::Opens(session)));
}

#[cfg(test)]
mod tests {
    // WSEL-03 of the web monitor acceptance documents, at Contract: what
    // is remembered of what the web views do, and which `hello` brings it
    // back. Each expectation is written from that row, from resolution
    // #239, item 5, and from the web view protocol's Hello section.
    use super::*;
    use crate::{
        asked::Code,
        hello::tests::HELLO,
        log::tests::{Held, logged},
        signin::tests::{HERE, paired_at},
        views::tests::{AT, Frame, Hall, told},
    };
    use serde_json::{Value, json};
    use std::time::Duration;

    /// A hall whose file holds the pairing that its web views sign in
    /// with, and that pairing.
    fn hall() -> (Hall, Paired) {
        let hall = Hall::new();
        let paired = paired_at(HERE, "Phone");
        browsers::add(hall.home.path(), &paired.browser, Duration::ZERO).unwrap();
        (hall, paired)
    }

    fn last(hall: &Hall, paired: &Paired) -> Option<String> {
        browsers::last_shown(hall.home.path(), paired).unwrap()
    }

    /// The request `kind` for `session`.
    fn request(kind: &str, session: &str) -> Vec<Frame> {
        let request = json!({ "type": kind, "id": 1, "session": session });
        vec![Frame::text(request.to_string())]
    }

    /// WSEL-03: a session that a web view's user chose, or took control
    /// of, is what its paired browser showed last, once the web view is
    /// told so. One that was refused is not, nor is a session that another
    /// request names, as `session_acknowledge` does.
    #[test]
    fn wsel_03_what_a_user_chose_is_what_their_browser_showed_last() {
        for (kind, answer, remembered) in [
            ("session_select", Ok(()), "0b7d"),
            ("session_take_control", Ok(()), "0b7d"),
            ("session_select", Err(Code::Gone), "0b7c"),
            ("session_take_control", Err(Code::Unavailable), "0b7c"),
            ("session_acknowledge", Ok(()), "0b7c"),
        ] {
            let (mut hall, paired) = hall();
            browsers::shows(hall.home.path(), &paired, "0b7c").unwrap();
            let mut browser = hall.opened();
            hall.answers = Some(answer);
            hall.sent(browser.get_ref(), request(kind, "0b7d"), AT);
            assert_eq!(told(&mut browser)["error"] == Value::Null, answer.is_ok());
            assert_eq!(last(&hall, &paired).as_deref(), Some(remembered), "{kind}");
        }
        let (mut hall, paired) = hall();
        let mut browser = hall.opened();
        hall.answers = Some(Ok(()));
        let saves = json!({
            "type": "annotations_set", "id": 1, "session": "0b7d", "name": "api",
        });
        hall.sent(browser.get_ref(), vec![Frame::text(saves.to_string())], AT);
        assert_eq!(told(&mut browser)["error"], Value::Null);
        assert_eq!(last(&hall, &paired), None);
    }

    /// A choice stands when it cannot be saved. The log says so, and does
    /// not name the session.
    #[test]
    fn wsel_03_a_choice_that_cannot_be_saved_is_recorded_without_its_session() {
        let (mut hall, _) = hall();
        let mut browser = hall.opened();
        let file = hall.home.path().join("browsers.json");
        std::fs::write(&file, "damaged").unwrap();
        hall.answers = Some(Ok(()));
        let log = Held::with_room(64);
        logged(&log, |_| {
            hall.sent(browser.get_ref(), request("session_select", "0b7d"), AT);
        });
        assert_eq!(told(&mut browser)["error"], Value::Null);
        let log = log.text();
        assert!(log.contains("session shown last not saved"), "{log}");
        assert!(!log.contains("0b7d"), "{log}");
    }

    /// WSEL-03: a page that its user opened goes to the session its paired
    /// browser showed last, as the file has it when the page says `hello`.
    /// One that connected by itself or from a notification does not, nor
    /// one whose browser showed none, nor one whose pairing is not in the
    /// file.
    #[test]
    fn wsel_03_only_a_page_that_its_user_opened_goes_to_the_session_shown_last() {
        let user = r#""opened":"user""#;
        for (opened, shown, goes) in [
            (user, Some("0b7c"), true),
            (user, None, false),
            (r#""opened":"itself""#, Some("0b7c"), false),
            (r#""opened":"notification""#, Some("0b7c"), false),
        ] {
            let (mut hall, paired) = hall();
            let stream = hall.signs_in();
            if let Some(shown) = shown {
                browsers::shows(hall.home.path(), &paired, shown).unwrap();
            }
            let hello = HELLO.replacen(user, opened, 1);
            hall.sent(&stream, vec![Frame::text(hello)], AT);
            let asked = hall.lines.asked().remove(0).asks;
            assert!(matches!(asked[0], Ask::Report(_)), "{asked:?}");
            let expected: &[Ask] = match goes {
                true => &[Ask::Opens("0b7c".to_owned())],
                false => &[],
            };
            assert_eq!(asked[1..], *expected, "{opened} {shown:?}");
        }
    }
}
