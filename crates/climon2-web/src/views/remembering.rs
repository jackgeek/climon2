//! The session that a paired browser showed last (#1370; resolution #239,
//! item 5): the web monitor remembers it with the pairing
//! ([`crate::browsers`]), and a page that its user opens or reloads goes
//! there.
//!
//! - What is remembered is what a user did: the last session that a web
//!   view of the browser selected, went to by the attention jump, or took
//!   control of, by its user's act.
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
//! - A page that a tap on a notification opened goes to that
//!   notification's session instead (#1424; resolution #927, items 26 and
//!   27). The tap changes nothing of what is remembered here.
use super::{Member, News, Open, Revoking};
use crate::{
    browsers::{self, Paired},
    hello::{Hello, Message},
    records,
    showing::{Ask, Line, Page},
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
/// of `news`, and by that which page it is. When its user opened the page,
/// the page goes to the session that its browser showed last. With none, or
/// while the file cannot be read, it goes nowhere. When the page connected
/// again by itself, it comes back to the session that it names
/// (`library::resuming`). When a tap on a notification opened it, it goes
/// to the session that the notification's number stands for, and nowhere
/// when the number stands for none: the notification proved nothing, and
/// this web view signed in as every one does (THR-16).
pub(super) fn opens(hello: &Hello, line: &Line, browser: &Member, news: &News<'_>) {
    line.ask(Ask::Page(Page::of(&browser.paired.browser, hello.page())));
    if let Some(session) = hello.returns_to() {
        line.returns(session);
    }
    let last = || browsers::last_shown(&news.revoking.folder, &browser.paired);
    let session = hello.by_user().then(last);
    let session = session.and_then(Result::ok).flatten();
    session
        .into_iter()
        .for_each(|session| line.ask(Ask::Opens(session)));
    tapped(hello.tapped(), line, news);
}

/// The web view of `line` goes to the session that the notification with
/// the number `number` was about, when its user tapped one and the number
/// stands for a session. Any other number changes nothing: nobody is told
/// that it stands for none.
fn tapped(number: Option<u64>, line: &Line, news: &News<'_>) {
    let session = number.and_then(|number| news.notifications.tapped(number));
    session
        .into_iter()
        .for_each(|session| line.ask(Ask::Taps(session)));
}

impl Open {
    /// Takes `message` when it says that the user of a page that is open
    /// tapped a notification (web view protocol, `notification_tap`).
    /// Gives that it was taken, as an error, and otherwise the message
    /// back.
    pub(super) fn taps(&mut self, message: Message, news: &News<'_>) -> Result<Message, bool> {
        let Message::NotificationTap { notification } = message else {
            return Ok(message);
        };
        tapped(Some(notification), self.shows.line(), news);
        Err(true)
    }
}

#[cfg(test)]
mod tests {
    // WSEL-03 of the web monitor acceptance documents, at Contract: what
    // is remembered of what the web views do, and which `hello` brings it
    // back. Each expectation is written from that row, from resolution
    // #239, item 5, and from the web view protocol's Hello section.
    use super::*;
    use crate::{
        asked::{Code, Refusal},
        hello::tests::HELLO,
        log::tests::{Held, logged},
        showing::Request,
        signin::tests::{HERE, paired_at},
        socket::tests::browser,
        views::tests::{AT, FIRST, Frame, Hall, quiet, told},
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

    /// WSEL-03: so is the session that the attention jump went to, which the
    /// library's thread names, once. A jump that went nowhere changes nothing.
    #[test]
    fn wsel_03_the_session_of_a_jump_is_what_its_browser_showed_last() {
        let (mut hall, paired) = hall();
        browsers::shows(hall.home.path(), &paired, "0b7c").unwrap();
        let mut browser = hall.opened();
        let view = hall.lines.asked()[0].view;
        let mut id = 0;
        let mut jumps = |hall: &mut Hall, answer: Result<(), Code>| {
            id += 1;
            let request = json!({ "type": "attention_jump", "id": id });
            hall.sent(
                browser.get_ref(),
                vec![Frame::text(request.to_string())],
                AT,
            );
            let asked = hall.lines.asked().remove(0).asks;
            assert_eq!(asked, [Ask::Request(Request::Jump)]);
            if answer.is_ok() {
                hall.lines.jumped(view, "0b7d".to_owned());
            }
            let refused = |code| Refusal { code, text: None };
            hall.lines.answer(view, answer.map_err(refused));
            hall.turn(&[false], AT);
            assert_eq!(told(&mut browser)["error"] == Value::Null, answer.is_ok());
            last(hall, &paired)
        };
        let nowhere = Err(Code::Unavailable);
        assert_eq!(jumps(&mut hall, nowhere).as_deref(), Some("0b7c"));
        assert_eq!(jumps(&mut hall, Ok(())).as_deref(), Some("0b7d"));
        browsers::shows(hall.home.path(), &paired, "0b7c").unwrap();
        assert_eq!(jumps(&mut hall, nowhere).as_deref(), Some("0b7c"));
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

    /// WSEL-03, WLOSS-10: a page that its user opened goes to the session
    /// its paired browser showed last, as the file has it when the page says
    /// `hello`. One that connected again by itself comes back to the session
    /// that it names itself, whatever its browser showed last, and to none
    /// when it names none. One that a notification opened does neither
    /// (`wpush_09_…` has where it goes), nor
    /// does one that was opened whose browser showed none. Each says which
    /// page of which browser it is.
    #[test]
    fn wloss_10_a_page_goes_where_it_was_opened_or_comes_back_to_where_it_was() {
        let user = r#""opened":"user""#;
        let opens = || Some(Ask::Opens("0b7c".to_owned()));
        let returns = || Some(Ask::Returns("0b7d".to_owned()));
        for (opened, session, shown, asks) in [
            (user, "null", Some("0b7c"), opens()),
            (user, "null", None, None),
            (user, r#""0b7d""#, None, None),
            (r#""opened":"itself""#, r#""0b7d""#, Some("0b7c"), returns()),
            (r#""opened":"itself""#, r#""0b7d""#, None, returns()),
            (r#""opened":"itself""#, "null", Some("0b7c"), None),
            (
                r#""opened":"notification""#,
                r#""0b7d""#,
                Some("0b7c"),
                None,
            ),
        ] {
            let (mut hall, paired) = hall();
            let stream = hall.signs_in();
            if let Some(shown) = shown {
                browsers::shows(hall.home.path(), &paired, shown).unwrap();
            }
            let hello = HELLO.replacen(user, opened, 1);
            let hello = hello.replacen("\"session\":null", &format!("\"session\":{session}"), 1);
            hall.sent(&stream, vec![Frame::text(hello)], AT);
            let asked = hall.lines.asked().remove(0).asks;
            assert!(matches!(asked[0], Ask::Report(_)), "{asked:?}");
            let page = Page::of(&paired.browser, "00112233445566778899aabbccddeeff");
            assert_eq!(asked[1], Ask::Page(page));
            let expected = Vec::from_iter(asks);
            assert_eq!(asked[2..], *expected, "{opened} {session} {shown:?}");
        }
    }

    /// WPUSH-09 (N26-27; THR-16): a page that a tap on a notification
    /// opened goes to the session that the notification's number stands
    /// for, whatever its browser showed last and whatever session the page
    /// names. A number that stands for no session, as a made-up one does,
    /// brings it nowhere, and so does a tap without a number. A number is
    /// acted on only when the page says that a notification opened it.
    #[test]
    fn wpush_09_a_tapped_page_goes_to_its_notifications_session_and_a_made_up_one_nowhere() {
        let taps = || Some(Ask::Taps("0b7e".to_owned()));
        let opens = || Some(Ask::Opens("0b7c".to_owned()));
        let returns = || Some(Ask::Returns("0b7d".to_owned()));
        for (opened, number, asks) in [
            ("notification", "41", taps()),
            ("notification", "42", None),
            ("notification", "0", None),
            ("notification", "9007199254740991", None),
            ("notification", "null", None),
            ("user", "41", opens()),
            ("itself", "41", returns()),
        ] {
            let (mut hall, paired) = hall();
            hall.notifications.numbers("0b7e", 41);
            let stream = hall.signs_in();
            browsers::shows(hall.home.path(), &paired, "0b7c").unwrap();
            let hello = HELLO.replacen("\"user\"", &format!("\"{opened}\""), 1);
            let hello = hello.replacen("\"session\":null", "\"session\":\"0b7d\"", 1);
            let number = format!("\"notification\":{number}");
            let hello = hello.replacen("\"notification\":null", &number, 1);
            hall.sent(&stream, vec![Frame::text(hello)], AT);
            let asked = hall.lines.asked().remove(0).asks;
            let expected = Vec::from_iter(asks);
            assert_eq!(asked[2..], *expected, "{opened} {number}");
            // The tap is no choice that the browser's record keeps.
            assert_eq!(last(&hall, &paired).as_deref(), Some("0b7c"));
        }
        // Where notifications are not offered no number is a session.
        let (mut hall, _) = hall();
        hall.notifications = crate::push::Subscribers::none("They are not offered here.");
        let stream = hall.signs_in();
        let hello = HELLO.replacen("\"user\"", "\"notification\"", 1);
        let hello = hello.replacen("\"notification\":null", "\"notification\":41", 1);
        hall.sent(&stream, vec![Frame::text(hello)], AT);
        assert_eq!(hall.lines.asked().remove(0).asks.len(), 2);
    }

    /// WPUSH-09 (N26-27; THR-16): a page that is open says that its user
    /// tapped a notification, and goes to the session that the
    /// notification's number stands for. A number that stands for none
    /// changes nothing, and the web view stays connected.
    #[test]
    fn wpush_09_an_open_page_goes_to_the_session_of_a_notification_its_user_tapped() {
        let (mut hall, _) = hall();
        hall.notifications.numbers("0b7e", 41);
        let stream = hall.signs_in();
        hall.sent(&stream, vec![Frame::text(HELLO)], AT);
        // What it asked before is taken.
        assert_eq!(hall.lines.asked().len(), 1);
        let tap = |number: u64| {
            Frame::text(json!({ "type": "notification_tap", "notification": number }).to_string())
        };
        for (number, asks) in [
            (41, vec![Ask::Taps("0b7e".to_owned())]),
            (42, vec![]),
            (0, vec![]),
            (9_007_199_254_740_991, vec![]),
        ] {
            hall.sent(&stream, vec![tap(number)], AT);
            assert_eq!(hall.lines.asked().remove(0).asks, asks, "{number}");
            assert_eq!(hall.views.len(), 1, "{number}");
        }
    }

    /// A page that connected again by itself is told nothing of its state
    /// until it is known how its session stands, and then all of it, in
    /// its order. It is answered meanwhile that the web monitor is there.
    #[test]
    fn wloss_10_a_page_is_told_its_state_once_its_session_is_known() {
        let (mut hall, _) = hall();
        let stream = hall.signs_in();
        let hello = HELLO.replacen("\"user\"", "\"itself\"", 1).replacen(
            "\"session\":null",
            "\"session\":\"0b7c\"",
            1,
        );
        let ping = Frame::text("{\"type\":\"ping\"}");
        hall.sent(&stream, vec![Frame::text(hello), ping], AT);
        let mut browser = browser(stream);
        assert_eq!(told(&mut browser)["type"], "pong");
        hall.turn(&[false], AT);
        assert!(quiet(browser.get_ref()));
        let view = hall.lines.asked().remove(0).view;
        hall.lines.select(
            view,
            "{\"type\":\"selection\",\"session\":\"0b7c\"}".to_owned(),
        );
        hall.lines.came(view);
        hall.turn(&[false], AT);
        let state = FIRST.map(|_| told(&mut browser));
        assert_eq!(state.each_ref().map(|told| told["type"].clone()), FIRST);
        assert_eq!(state[3]["session"], "0b7c");
    }
}
