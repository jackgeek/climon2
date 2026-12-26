//! What a web view asks to have deleted (web view protocol,
//! `session_delete`): a session, with the offer that its user confirmed.
//! It is asked of the thread that owns the monitor library, which begins
//! the Delete only when that is still the offer, and the request has its
//! `result` once it has answered ([`crate::library`]). Any web view may
//! delete any session that is listed, whether it selected it or not.
use super::Open;
use crate::{
    deleting::Delete,
    hello::Message,
    showing::{Ask, Listed, Request},
};

impl Open {
    /// Takes `message` when it is a `session_delete`. Gives whether it was
    /// taken, as an error, and otherwise the message back.
    pub(super) fn deletes(&mut self, message: Message) -> Result<Message, bool> {
        match message {
            Message::SessionDelete { id, session, offer } => {
                let delete = Delete { session, offer };
                Err(self.asks(id, Ask::Request(Request::Listed(Listed::Delete(delete)))))
            }
            other => Ok(other),
        }
    }
}

#[cfg(test)]
mod tests {
    // WSEL-11 of the web monitor acceptance documents, in the crate: what
    // of a `session_delete` reaches the thread that owns the monitor
    // library, and what a web view is answered. Each expectation is written
    // from the web view protocol's page for `session_delete`.
    use super::super::tests::{AT, Frame, Hall, told};
    use super::*;
    use crate::{
        asked::{Code, Refusal},
        deleting::Offered,
    };
    use serde_json::json;

    /// WSEL-11: the request reaches that thread as the web view made it,
    /// once, and has its one `result` when the thread has answered: done,
    /// or refused because the offer is another now. One whose number does
    /// not rise is a violation: it closes the connection and nothing of it
    /// is done, so no Delete is asked for twice.
    #[test]
    fn wsel_11_a_delete_is_asked_once_and_answered_once() {
        for (offer, offered, answer, error) in [
            ("terminate", Offered::Terminate, Ok(()), json!(null)),
            (
                "remove",
                Offered::Remove,
                Err(Refusal {
                    code: Code::Conflict,
                    text: None,
                }),
                json!({ "code": "conflict", "text": null }),
            ),
        ] {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            hall.lines.asked();
            let delete = json!({
                "type": "session_delete", "id": 4, "session": "0b7c", "offer": offer,
            });
            let sent = Frame::text(delete.to_string());
            hall.sent(browser.get_ref(), vec![sent.clone()], AT);
            let asked = hall.lines.asked().remove(0);
            let delete = Delete {
                session: "0b7c".to_owned(),
                offer: offered,
            };
            assert_eq!(
                asked.asks,
                [Ask::Request(Request::Listed(Listed::Delete(delete)))]
            );
            hall.lines.answer(asked.view, answer);
            hall.turn(&[false], AT);
            let result = json!({ "type": "result", "id": 4, "error": error });
            assert_eq!(told(&mut browser), result);
            hall.sent(browser.get_ref(), vec![sent], AT);
            assert!(hall.lines.asked().iter().all(|asked| asked.asks.is_empty()));
        }
    }
}
