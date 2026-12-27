//! What a web view says of the toast it was told of (web view protocol,
//! `toast_shown`, `toast_blocked` and `toast_dismissed`), and the toast
//! that the web monitor raises for one web view: that a preference its
//! user chose could not be saved. All of it goes to the thread that owns
//! the monitor library, which has the one queue ([`crate::library`]).
use super::Open;
use crate::{
    asked::Answer,
    hello::Message,
    showing::{Ask, How, Line, Toasted},
};

impl Open {
    /// Takes `message` when it is about a toast. Gives that it was taken,
    /// as an error, and otherwise the message back. Which toast it names is
    /// judged where the toasts are: that one may be over by now.
    pub(super) fn toasts(&mut self, message: Message) -> Result<Message, bool> {
        let (toast, how) = match message {
            Message::ToastShown { toast } => (toast, How::Shown),
            Message::ToastBlocked { toast, held } => (toast, blocked(held)),
            Message::ToastDismissed { toast } => (toast, How::Dismissed),
            other => return Ok(other),
        };
        self.shows.line().ask(Ask::Toast(Toasted { toast, how }));
        Err(true)
    }
}

/// What a web view did that has no clear spot for a toast, or that `held`
/// it back.
fn blocked(held: bool) -> How {
    if held { How::Held } else { How::Blocked }
}

/// The web view of `line` says in a toast why the choice of a preference
/// that came to `answer` was not saved, if it was not. The choice holds all
/// the same.
pub(super) fn unsaved(line: &Line, answer: Option<&Answer>) {
    let refused = answer.and_then(|answer| answer.as_ref().err());
    let why = refused.and_then(|refusal| refusal.text.as_ref());
    why.into_iter()
        .for_each(|why| line.ask(Ask::Notice(format!("Could not save preferences: {why}"))));
}

#[cfg(test)]
mod tests {
    // WTOAST-01, WTOAST-02 and WPREF-03 of the web monitor acceptance
    // documents, in the crate: what a web view says of a toast reaches the
    // thread that owns the monitor library. Each expectation is written
    // from the web view protocol's pages for these messages.
    use super::super::tests::{AT, Frame, Hall, told};
    use super::*;
    use crate::{asked::Code, asked::Refusal, showing::NO_TOAST};
    use serde_json::{Value, json};

    /// What the web views asked of the library's thread since this was last
    /// read, but what they report of themselves.
    fn asks(hall: &Hall) -> Vec<Ask> {
        let asked = hall.lines.asked().into_iter();
        let asks = asked.flat_map(|asked| asked.asks);
        asks.filter(|ask| !matches!(ask, Ask::Report(_))).collect()
    }

    /// WTOAST-01, WTOAST-02: what a web view did with a toast is asked in
    /// the order it said it, and has no answer. A toast without its number
    /// closes the connection.
    #[test]
    fn wtoast_01_what_a_web_view_did_with_a_toast_reaches_the_library() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        asks(&hall);
        let said = [
            json!({ "type": "toast_blocked", "toast": 4, "held": false }),
            json!({ "type": "toast_blocked", "toast": 4, "held": true }),
            json!({ "type": "toast_shown", "toast": 4 }),
            json!({ "type": "toast_dismissed", "toast": 4 }),
        ];
        let frames = said.map(|said| Frame::text(said.to_string()));
        hall.sent(browser.get_ref(), frames.into(), AT);
        let did = [How::Blocked, How::Held, How::Shown, How::Dismissed];
        assert_eq!(
            asks(&hall),
            did.map(|how| Ask::Toast(Toasted { toast: 4, how }))
        );

        let view = hall.lines.asked()[0].view;
        for toast in ["{\"type\":\"toast\",\"toast\":{\"id\":5}}", NO_TOAST] {
            hall.lines.toast(view, toast.to_owned());
            hall.turn(&[false], AT);
            let said: Value = serde_json::from_str(toast).unwrap();
            assert_eq!(told(&mut browser), said, "and no answer before it");
        }

        // The bell of a toast comes after the toast, and once.
        hall.lines.bell(view, Some(6));
        hall.lines
            .toast(view, "{\"type\":\"toast\",\"toast\":{\"id\":6}}".to_owned());
        hall.turn(&[false], AT);
        assert_eq!(told(&mut browser)["toast"]["id"], 6);
        assert_eq!(told(&mut browser), json!({ "type": "bell", "toast": 6 }));
        hall.lines.toast(view, NO_TOAST.to_owned());
        hall.turn(&[false], AT);
        assert_eq!(told(&mut browser)["type"], "toast", "and no bell before it");

        let nameless = Frame::text("{\"type\":\"toast_shown\"}".to_owned());
        hall.sent(browser.get_ref(), vec![nameless], AT);
        assert_eq!(asks(&hall), []);
        let closed = browser.read().unwrap();
        let tungstenite::Message::Close(Some(frame)) = closed else {
            panic!("{closed:?}");
        };
        assert_eq!(u16::from(frame.code), 4007);
    }

    /// WPREF-03: the web view whose choice was not saved says why in a
    /// toast. A choice that was saved, or that there is not, says nothing.
    #[test]
    fn wpref_03_a_choice_that_was_not_saved_is_said_in_a_toast() {
        let exchange = crate::showing::Exchange::default();
        let line = exchange.line(crate::showing::tests::VIEWED);
        exchange.asked();
        unsaved(&line, None);
        unsaved(&line, Some(&Ok(())));
        assert_eq!(exchange.asked()[0].asks, []);
        let refused = Refusal {
            code: Code::NotSaved,
            text: Some("Permission denied".to_owned()),
        };
        unsaved(&line, Some(&Err(refused)));
        let said = "Could not save preferences: Permission denied".to_owned();
        assert_eq!(exchange.asked()[0].asks, [Ask::Notice(said)]);
    }
}
