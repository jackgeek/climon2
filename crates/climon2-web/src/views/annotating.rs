//! What a web view asks of a session's annotations (web view protocol,
//! `annotations_set`): one field to save. The value is checked here, on
//! the loop that serves the browsers, against the limits of a session
//! daemon ([`crate::annotating`]): one that fails is refused at once, and
//! neither the thread that owns the monitor library nor any daemon sees
//! it. One that passes is asked of that thread, and the request has its
//! `result` once the session's daemon has answered.
//!
//! Any web view may save for any session that is listed: the one it
//! selected or another, whether it shows that session's own screen or its
//! take control screen. Annotations are a session's, and whoever may see
//! the session may change them (resolution #1138).
use super::Open;
use crate::{
    hello::Message,
    showing::{Ask, Listed, Request},
};

impl Open {
    /// Takes `message` when it is an `annotations_set`. Gives whether it
    /// was taken, as an error, and otherwise the message back.
    pub(super) fn annotates(&mut self, message: Message) -> Result<Message, bool> {
        let set = match message {
            Message::AnnotationsSet(set) => set,
            other => return Ok(other),
        };
        Err(match set.save() {
            Ok((id, save)) => self.asks(id, Ask::Request(Request::Listed(Listed::Save(save)))),
            Err((id, refusal)) => self.requests.answers(id, || Some(Err(refusal))),
        })
    }
}

#[cfg(test)]
mod tests {
    // WANN-06 of the web monitor acceptance documents, in the crate: which
    // saves reach the thread that owns the monitor library, and what a web
    // view is answered. Each expectation is written from resolution #1138
    // (items 18 and 42) and the web view protocol's page for
    // `annotations_set`.
    use super::super::tests::{AT, Frame, Hall, quiet, told};
    use super::*;
    use crate::{
        annotating::Save,
        asked::{Code, Refusal},
        socket::tests::framed,
    };
    use climon2_core::wire::{Change, Color, Name, Note};
    use climon2_test_term::give_up;
    use serde_json::{Value, json};
    use std::{io::Write, net::TcpStream};
    use tungstenite::WebSocket;

    const SESSION: &str = "0b7c0000-0000-4000-8000-000000000001";

    /// The request `id` that saves `value` as `field` of [`SESSION`].
    fn set(id: u64, field: &str, value: Value) -> Value {
        let mut set = json!({ "type": "annotations_set", "id": id, "session": SESSION });
        set[field] = value;
        set
    }

    /// The one web view's browser sends `message`, and a turn reads it.
    fn sends(hall: &mut Hall, browser: &WebSocket<TcpStream>, message: &Value) {
        let frame = Frame::text(message.to_string());
        hall.sent(browser.get_ref(), vec![frame], AT);
    }

    /// What the one web view asked of the library's thread since this was
    /// last read, but what it reports of itself.
    fn asks(hall: &Hall) -> Vec<Ask> {
        let asked = hall.lines.asked().into_iter();
        let asks = asked.flat_map(|asked| asked.asks);
        asks.filter(|ask| !matches!(ask, Ask::Report(_))).collect()
    }

    fn save(change: Option<Change>) -> Ask {
        Ask::Request(Request::Listed(Listed::Save(Save {
            session: SESSION.to_owned(),
            change: change.expect("a change of one field"),
        })))
    }

    /// The `result` of the request `id` that was refused with `code` and
    /// `text`.
    fn refused(id: u64, code: &str, text: &str) -> Value {
        json!({ "type": "result", "id": id, "error": { "code": code, "text": text } })
    }

    /// WANN-06 (AN18, AN42): a value at its limit is asked of the library's
    /// thread exactly as it was sent, and the request has its one `result`
    /// only once that thread has answered: until then nothing more is read
    /// from the web view. What the thread answers is the `result`.
    #[test]
    fn wann_06_a_value_within_the_limits_is_saved_and_answered_once() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let view = hall.lines.asked()[0].view;
        let name = "é".repeat(64);
        sends(&mut hall, &browser, &set(3, "name", json!(name)));
        let named = Change::new(Some(Name::new(name)), None, None);
        assert_eq!(asks(&hall), [save(named)]);
        assert!(quiet(browser.get_ref()), "its answer is awaited");
        // What it sends meanwhile is not read before the answer.
        let note = "n".repeat(4096);
        let next = Frame::text(set(4, "note", json!(note)).to_string());
        let mut stream = browser.get_ref();
        stream.write_all(&framed(vec![next])).unwrap();
        give_up::wait_for("the next request to arrive", || {
            hall.reached(0).then_some(())
        });
        hall.turn(&[true], AT);
        assert_eq!(asks(&hall), []);
        hall.lines.answer(view, Ok(()));
        hall.turn(&[true], AT);
        let done = json!({ "type": "result", "id": 3, "error": null });
        assert_eq!(told(&mut browser), done);
        hall.turn(&[true], AT);
        let noted = Change::new(None, None, Some(Note::new(note)));
        assert_eq!(asks(&hall), [save(noted)]);
        let (code, text) = (Code::Unavailable, Some("Not connected".to_owned()));
        hall.lines.answer(view, Err(Refusal { code, text }));
        hall.turn(&[false], AT);
        assert_eq!(
            told(&mut browser),
            refused(4, "unavailable", "Not connected")
        );

        sends(
            &mut hall,
            &browser,
            &set(5, "colour", json!("bright-black")),
        );
        let coloured = Change::new(None, Some(Some(Color::BrightBlack)), None);
        assert_eq!(asks(&hall), [save(coloured)]);
        hall.lines.answer(view, Ok(()));
        hall.turn(&[false], AT);
        assert_eq!(told(&mut browser)["id"], 5);
        sends(&mut hall, &browser, &set(6, "colour", Value::Null));
        assert_eq!(asks(&hall), [save(Change::new(None, Some(None), None))]);
        assert_eq!(hall.views.len(), 1);
    }

    /// WANN-06 (AN18, AN42): a value one over its limit, one with a control
    /// character and a colour that is none of the sixteen are refused by
    /// the web monitor itself, at once. Nothing of them is asked of the
    /// library's thread, the error names the field and holds nothing of
    /// the value, and the web view goes on.
    #[test]
    fn wann_06_a_value_outside_the_limits_reaches_no_session() {
        let name = "name is not 1 to 64 characters without control characters";
        let note = "note is not 1 to 4,096 bytes without control characters but line feed and tab";
        let colour = "color is not a colour token";
        let cases = [
            ("name", "secret".repeat(11), name),
            ("name", "secret\u{1b}[2J".to_owned(), name),
            ("note", "secret".repeat(683), note),
            ("note", "secret\rvalue".to_owned(), note),
            ("colour", "secret".to_owned(), colour),
        ];
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        asks(&hall);
        for (id, (field, value, text)) in (3..).zip(cases) {
            sends(&mut hall, &browser, &set(id, field, json!(value)));
            let result = told(&mut browser);
            assert_eq!(result, refused(id, "invalid", text), "{field}");
            assert!(!result.to_string().contains("secret"), "{field}");
            assert_eq!(asks(&hall), [], "{field}");
        }
        assert_eq!(hall.views.len(), 1);
    }

    /// A save whose number does not rise is a protocol violation, whatever
    /// its value: nothing is asked, and the socket closes with 4007.
    #[test]
    fn wmsg_02_a_save_whose_number_does_not_rise_is_a_violation() {
        for value in ["api".to_owned(), "n".repeat(65)] {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            asks(&hall);
            sends(
                &mut hall,
                &browser,
                &json!({ "type": "pairing_cancel", "id": 3 }),
            );
            assert_eq!(told(&mut browser)["id"], 3);
            sends(&mut hall, &browser, &set(3, "name", json!(value)));
            assert_eq!(asks(&hall), []);
            let Frame::Close(Some(frame)) = browser.read().unwrap() else {
                panic!("no close");
            };
            assert_eq!(u16::from(frame.code), 4007);
        }
    }
}
