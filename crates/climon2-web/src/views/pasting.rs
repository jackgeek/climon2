//! A web view's paste (web view protocol, `paste` and `part`): the request
//! that begins it, and then its text. Whether the session takes it is
//! decided where the session is ([`crate::library`]), and is the request's
//! answer.
//!
//! So far a paste is one part. More parts, their acknowledgements and the
//! limit of a paste come with
//! [#1376](https://github.com/jackgeek/climon2/issues/1376): until then a
//! part that is not the first and the last is a violation.
use super::Open;
use crate::{
    hello::{Message, Part},
    pasted,
    showing::{Ask, Pasted, Request},
};

/// A paste that began, whose text has not come yet.
#[derive(Debug)]
pub(super) struct Begun {
    /// The number of its request.
    id: u64,
    session: String,
    restoration: u32,
}

impl Open {
    /// Takes `message` when it is of a paste. Gives whether it was taken,
    /// as an error, and otherwise the message back.
    pub(super) fn pastes(&mut self, message: Message) -> Result<Message, bool> {
        match message {
            Message::Paste {
                id,
                session,
                restoration,
            } => Err(self.begins_paste(Begun {
                id,
                session,
                restoration,
            })),
            Message::Part(part) => Err(self.takes_part(&part)),
            other => Ok(other),
        }
    }

    /// Takes the request that begins `paste`. False for a violation: one
    /// that is under way, one for a `show` that the web view was not
    /// sent, or a number that does not rise.
    fn begins_paste(&mut self, paste: Begun) -> bool {
        let allowed = self.paste.is_none() && self.shows.was_sent(paste.restoration);
        let begins = allowed && self.requests.begins(paste.id);
        if begins {
            self.paste = Some(paste);
        }
        begins
    }

    /// Takes the text of the paste under way: the library's thread is
    /// asked, and its answer is awaited. False for a violation: a part of
    /// no paste under way, or one that is not the whole of it.
    fn takes_part(&mut self, part: &Part) -> bool {
        let whole = part.number == 0 && part.last;
        let paste = self.paste.take_if(|paste| whole && paste.id == part.id);
        let Some(paste) = paste else {
            return false;
        };
        self.requests.ends(paste.id);
        self.shows.line().ask(Ask::Request(Request::Paste(Pasted {
            session: paste.session,
            restoration: paste.restoration,
            bytes: pasted::bytes(&part.text),
        })));
        true
    }
}

#[cfg(test)]
mod tests {
    // WTERM-05 of the web monitor acceptance documents, in the crate. Each
    // expectation is written from the web view protocol's pages of `paste`
    // and `part`.
    use super::super::tests::{AT, Frame, Hall, quiet, said, told};
    use super::*;
    use crate::{
        asked::{Code, Refusal},
        showing::tests::show,
    };
    use serde_json::{Value, json};
    use std::net::TcpStream;
    use tungstenite::WebSocket;

    /// A web view that was sent the `show` with the number 4, and its
    /// number for the library's thread.
    fn shown(hall: &mut Hall) -> (WebSocket<TcpStream>, crate::showing::Viewing) {
        let mut browser = hall.opened();
        let view = hall.lines.asked()[0].view;
        hall.lines.show(view, show(4, b""));
        hall.turn(&[false], AT);
        assert_eq!(browser.read().unwrap(), Frame::text("show 4"));
        (browser, view)
    }

    fn paste(id: u64, restoration: u32) -> Value {
        json!({ "type": "paste", "id": id, "session": "0b7c", "restoration": restoration })
    }

    fn part(id: u64, text: &str) -> Value {
        json!({ "type": "part", "id": id, "number": 0, "text": text, "last": true })
    }

    fn sends(hall: &mut Hall, browser: &WebSocket<TcpStream>, message: &Value) {
        let message = Frame::text(message.to_string());
        hall.sent(browser.get_ref(), vec![message], AT);
    }

    /// What the web view asked since this was last read.
    fn asks(hall: &Hall) -> Vec<Ask> {
        let asked = hall.lines.asked().into_iter();
        asked.flat_map(|asked| asked.asks).collect()
    }

    fn pasted(restoration: u32, bytes: &[u8]) -> Ask {
        Ask::Request(Request::Paste(Pasted {
            session: "0b7c".to_owned(),
            restoration,
            bytes: bytes.to_vec(),
        }))
    }

    /// `message` is a violation, and asks nothing. A `ping` follows it, so
    /// that a socket which stays open answers instead of leaving the test
    /// to wait.
    fn closes(hall: &mut Hall, browser: &mut WebSocket<TcpStream>, message: &Value, why: &str) {
        let ping = json!({ "type": "ping" });
        let sent = [message, &ping].map(|message| Frame::text(message.to_string()));
        hall.sent(browser.get_ref(), sent.to_vec(), AT);
        assert_eq!(asks(hall), [], "{why}");
        let Frame::Close(Some(frame)) = browser.read().unwrap() else {
            panic!("no close: {why}");
        };
        assert_eq!(u16::from(frame.code), 4007, "{why}");
    }

    /// Nothing of a paste is asked before its text has come, and what the
    /// library's thread answers is its one `result`. Other messages and
    /// other requests may come between the two.
    #[test]
    fn wterm_05_a_paste_is_passed_on_whole_and_answered_once() {
        let mut hall = Hall::new();
        let (mut browser, view) = shown(&mut hall);
        sends(&mut hall, &browser, &paste(3, 4));
        assert_eq!(asks(&hall), []);
        assert!(quiet(browser.get_ref()));
        sends(&mut hall, &browser, &json!({ "type": "ping" }));
        assert_eq!(said(&mut browser), "pong");
        let cancel = json!({ "type": "pairing_cancel", "id": 5 });
        sends(&mut hall, &browser, &cancel);
        assert_eq!(told(&mut browser)["id"], 5);
        sends(&mut hall, &browser, &part(3, "one\r\ntwo\u{1b}"));
        assert_eq!(asks(&hall), [pasted(4, b"one\rtwo")]);
        assert!(quiet(browser.get_ref()), "its answer is awaited");
        hall.lines.answer(view, Ok(()));
        hall.turn(&[false], AT);
        let result = json!({ "type": "result", "id": 3, "error": null });
        assert_eq!(told(&mut browser), result);

        // One for the picture before is the library's thread's to refuse.
        sends(&mut hall, &browser, &paste(6, 3));
        sends(&mut hall, &browser, &part(6, "x"));
        assert_eq!(asks(&hall), [pasted(3, b"x")]);
        let (code, text) = (Code::Unavailable, None);
        hall.lines.answer(view, Err(Refusal { code, text }));
        hall.turn(&[false], AT);
        let error = json!({ "code": "unavailable", "text": null });
        let result = json!({ "type": "result", "id": 6, "error": error });
        assert_eq!(told(&mut browser), result);
        assert_eq!(hall.views.len(), 1);
    }

    /// What is no paste of the protocol closes the socket, and nothing of it
    /// is passed on.
    #[test]
    fn wmsg_02_a_paste_that_is_not_as_the_protocol_has_it_is_a_violation() {
        let with = |field: &str, value: Value| {
            let mut part = part(3, "x");
            part[field] = value;
            part
        };
        for (why, messages) in [
            ("a show it was not sent", vec![paste(3, 5)]),
            ("a part of nothing", vec![part(3, "x")]),
            (
                "a second part",
                vec![paste(3, 4), part(3, "x"), part(3, "x")],
            ),
            ("two at once", vec![paste(3, 4), paste(4, 4)]),
            ("another's part", vec![paste(3, 4), part(4, "x")]),
            ("not the first", vec![paste(3, 4), with("number", json!(1))]),
            (
                "not the last",
                vec![paste(3, 4), with("last", json!(false))],
            ),
            (
                "a number that stays",
                vec![json!({ "type": "pairing_cancel", "id": 3 }), paste(3, 4)],
            ),
        ] {
            let mut hall = Hall::new();
            let (mut browser, view) = shown(&mut hall);
            let (last, before) = messages.split_last().unwrap();
            for message in before {
                sends(&mut hall, &browser, message);
                if message["type"] != "paste" {
                    hall.lines.answer(view, Ok(()));
                    hall.turn(&[false], AT);
                    assert_eq!(told(&mut browser)["type"], "result", "{why}");
                }
            }
            asks(&hall);
            closes(&mut hall, &mut browser, last, why);
        }
        // Before any `show`.
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        asks(&hall);
        closes(&mut hall, &mut browser, &paste(0, 0), "no show yet");
    }
}
