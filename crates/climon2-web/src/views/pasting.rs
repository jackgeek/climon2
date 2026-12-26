//! A web view's paste (web view protocol, `paste` and `part`): the request
//! that begins it, and then its text. Whether the session takes it is
//! decided where the session is ([`crate::library`]), and is the request's
//! answer.
//!
//! The text comes as a run of parts ([`crate::parts`]), [`PASTE_MOST`] bytes
//! at most: the page sends nothing of a longer paste. It is made the
//! session's bytes once it is whole, since a line end may be cut in two.
use super::Open;
use crate::{
    hello::{Message, Part},
    parts::{Run, Taken},
    pasted,
    showing::{Ask, Pasted, Request},
};
use serde_json::json;

/// The most bytes of the text of one paste (resolution #1134, M22).
pub(crate) const PASTE_MOST: usize = 1 << 20;

/// A paste that began, whose text has not come whole yet.
#[derive(Debug)]
pub(super) struct Begun {
    /// The number of its request.
    id: u64,
    session: String,
    restoration: u32,
    /// What came of its text.
    text: Run,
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
                text: Run::new(PASTE_MOST),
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

    /// Takes a part of the text of the paste under way. False for a
    /// violation: a part of no paste under way, or one that its run does
    /// not take ([`Run::takes`]).
    fn takes_part(&mut self, part: &Part) -> bool {
        let paste = self.paste.as_mut().filter(|paste| paste.id == part.id);
        let taken = paste.and_then(|paste| paste.text.takes(part));
        match taken {
            Some(Taken::Whole(text)) => self.pasted(&text),
            Some(Taken::More) => {}
            None => return false,
        }
        true
    }

    /// The paste under way is whole, with this `text`: the library's
    /// thread is asked, and its answer is awaited.
    fn pasted(&mut self, text: &str) {
        if let Some(paste) = self.paste.take() {
            self.requests.ends(paste.id);
            self.shows.line().ask(Ask::Request(Request::Paste(Pasted {
                session: paste.session,
                restoration: paste.restoration,
                bytes: pasted::bytes(text),
            })));
        }
    }

    /// The `part_ack` message for what came of the paste under way since
    /// the last one. Its last part has none: the paste's `result` follows.
    pub(super) fn acknowledges(&mut self) -> Option<String> {
        let paste = self.paste.as_mut()?;
        let number = paste.text.acknowledges()?;
        let ack = json!({ "type": "part_ack", "id": paste.id, "number": number });
        Some(ack.to_string())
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
    use climon2_test_term::give_up;
    use serde_json::Value;
    use std::net::TcpStream;
    use tungstenite::WebSocket;

    /// A web view that was sent the `show` with the number 4, and its
    /// number for the library's thread.
    fn shown(hall: &mut Hall) -> (WebSocket<TcpStream>, crate::showing::Viewing) {
        let mut browser = hall.opened();
        // The newest: one whose connection was lost is named still.
        let view = hall.lines.asked().last().unwrap().view;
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

    /// A part of `bytes` bytes that is not the last.
    fn more(id: u64, number: u32, bytes: usize) -> Value {
        let text = "x".repeat(bytes);
        json!({ "type": "part", "id": id, "number": number, "text": text, "last": false })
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

    /// WMSG-05 (W4, M19): a paste of 1 MiB comes in parts, each of which is
    /// acknowledged but the last. Pings and other requests pass between
    /// them. Nothing is asked before the last part, and then all of it at
    /// once: a line end that was cut between two parts is one.
    #[test]
    fn wmsg_05_a_paste_in_parts_is_asked_whole_after_the_last() {
        let mut hall = Hall::new();
        let (mut browser, _) = shown(&mut hall);
        sends(&mut hall, &browser, &paste(3, 4));
        let mut text = String::new();
        for number in 0..20 {
            let mut part = more(3, number, 50_000);
            if number > 0 {
                // It begins with the line feed whose return ended the last.
                part["text"] = format!("\n{}\r", "x".repeat(49_998)).into();
            } else {
                part["text"] = format!("{}\r", "x".repeat(49_999)).into();
            }
            text.push_str(part["text"].as_str().unwrap());
            sends(&mut hall, &browser, &part);
            let ack = json!({ "type": "part_ack", "id": 3, "number": number });
            assert_eq!(told(&mut browser), ack);
        }
        sends(&mut hall, &browser, &json!({ "type": "ping" }));
        assert_eq!(said(&mut browser), "pong");
        let cancel = json!({ "type": "pairing_cancel", "id": 5 });
        sends(&mut hall, &browser, &cancel);
        assert_eq!(told(&mut browser)["id"], 5);
        assert_eq!(asks(&hall), []);
        let last = format!("\n{}", "y".repeat(48_575));
        text.push_str(&last);
        assert_eq!(text.len(), 1_048_576);
        let mut end = part(3, &last);
        end["number"] = json!(20);
        sends(&mut hall, &browser, &end);
        let typed = text.replace("\r\n", "\r");
        assert_eq!(asks(&hall), [pasted(4, typed.as_bytes())]);
        assert!(quiet(browser.get_ref()), "its answer is awaited");
    }

    /// WMSG-05: a run whose connection is lost is asked by nothing, and no
    /// other web view goes on with it.
    #[test]
    fn wmsg_05_a_lost_run_is_never_resumed() {
        let mut hall = Hall::new();
        let (mut browser, _) = shown(&mut hall);
        sends(&mut hall, &browser, &paste(3, 4));
        sends(&mut hall, &browser, &more(3, 0, 10));
        assert_eq!(told(&mut browser)["type"], "part_ack");
        drop(browser);
        give_up::wait_for("the connection to end", || {
            hall.turn(&[true], AT);
            (hall.views.len() == 0).then_some(())
        });
        assert_eq!(asks(&hall), []);
        let (mut browser, _) = shown(&mut hall);
        asks(&hall);
        let mut last = part(3, "x");
        last["number"] = json!(1);
        closes(&mut hall, &mut browser, &last, "a part of a lost run");
    }

    /// WTERM-06 (M23): a web view is told that its session could not take
    /// input, once for all that was lost since it was last told.
    #[test]
    fn wterm_06_discarded_input_is_said_once() {
        let mut hall = Hall::new();
        let (mut browser, view) = shown(&mut hall);
        hall.lines.discards(view);
        hall.lines.discards(view);
        hall.turn(&[false], AT);
        assert_eq!(told(&mut browser), json!({ "type": "input_discarded" }));
        hall.turn(&[false], AT);
        assert!(quiet(browser.get_ref()));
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
        // 20 parts of 50,000 bytes leave 48,576 of 1 MiB.
        let mut over: Vec<_> = (0..20).map(|number| more(3, number, 50_000)).collect();
        over.insert(0, paste(3, 4));
        over.push(more(3, 20, 48_577));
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
            ("over the limit", over),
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
                if message["last"] == false {
                    assert_eq!(told(&mut browser)["type"], "part_ack", "{why}");
                } else if message["type"] != "paste" {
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
