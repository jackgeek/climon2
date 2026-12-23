//! What a web view is told of the pairing that its paired browser started
//! (web view protocol, Pairing another browser): the `pairing` message
//! for the pairing as it stands, and the `notice` for one that ended with
//! nobody paired. A completed pairing has no notice: it is announced to
//! every web view.
//!
//! The pairing code is in the `pairing` message of the paired browser
//! that started the pairing, and in no other web view's.
use crate::pairing::{Ending, Mark, Shown};
use serde_json::json;

/// What a newer pairing's web view is told of the one it replaced.
pub(crate) const TOOK_PLACE: &str =
    "This pairing took the place of one that was under way, whose code no longer works.";

/// What a web view is told when the browser that waited cannot be
/// approved, because none waits for its paired browser's approval.
pub(crate) const NONE_WAITS: &str = "No browser is waiting for approval here.";

/// What a web view is told of a browser that was approved and could not
/// be saved. Why is in the log, and not in a message to a browser.
pub(crate) const NOT_SAVED: &str =
    "The browser could not be saved, so it was not paired. The web monitor's log says why.";

/// How the pairing of one paired browser stands, for a web view of it.
#[derive(Debug)]
pub(crate) struct Standing {
    /// The pairing under way that it started: the mark of what is shown
    /// of it, and its `pairing` message.
    pub(crate) under: Option<(Mark, String)>,
    /// The text of the `notice` for how its last pairing ended, when
    /// that was with nobody paired.
    pub(crate) ended: Option<String>,
}

/// The `pairing` message for a pairing of which `shown` is shown, or for
/// none.
pub(crate) fn message(shown: Option<&Shown<'_>>) -> String {
    let pairing = shown.map(|shown| match shown {
        Shown::Code {
            address,
            code,
            left,
        } => json!({
            "state": "code",
            "address": address,
            "code": code.text(),
            "expires_ms": u64::try_from(left.as_millis()).unwrap_or(u64::MAX),
        }),
        Shown::Check(browser) => json!({
            "state": "check",
            "address": browser.address,
            "check_number": browser.key.check_number().digits(),
            "suggested_name": browser.name.text(),
        }),
    });
    json!({ "type": "pairing", "pairing": pairing }).to_string()
}

/// The text of the `notice` for a pairing that ended as `ending`. None
/// for one that paired a browser.
pub(crate) fn notice(ending: &Ending) -> Option<String> {
    match ending {
        Ending::Paired(_) => None,
        Ending::Unpaired(why) => Some(format!("No browser was paired: {}.", why.said())),
        Ending::Failed(_) => Some(NOT_SAVED.to_owned()),
    }
}

/// The `notice` message that says `text`.
pub(crate) fn noticed(text: &str) -> String {
    json!({ "type": "notice", "text": text }).to_string()
}

#[cfg(test)]
mod tests {
    // Each expectation is written from the web view protocol's Pairing
    // another browser and the pages of `pairing` and `notice`.
    use super::*;
    use crate::{
        code::tests::code,
        key::tests::{BASE_POINT, CHECK_OF_BASE},
        pairing::{Why, tests::browser},
    };
    use serde_json::Value;
    use std::time::Duration;

    fn read(message: &str) -> Value {
        serde_json::from_str(message).unwrap()
    }

    /// W7: `pairing` is null with no pairing; with the code out it holds
    /// the code, the address the pairing is for and the whole
    /// milliseconds the code has left; and once a browser entered the
    /// code, that browser's check number, the name it gave itself and the
    /// address it used. A name is data: it is written as JSON writes it.
    #[test]
    fn the_pairing_message_says_what_the_protocol_says() {
        let none = json!({ "type": "pairing", "pairing": null });
        assert_eq!(read(&message(None)), none);

        let shown = |left| Shown::Code {
            address: "http://localhost:7280",
            code: code("7KQ2MZ4T"),
            left,
        };
        let expected = |expires_ms: u64| {
            json!({ "type": "pairing", "pairing": {
                "state": "code", "address": "http://localhost:7280",
                "code": "7KQ2MZ4T", "expires_ms": expires_ms,
            }})
        };
        let left = Duration::from_micros(119_999_999);
        assert_eq!(read(&message(Some(&shown(left)))), expected(119_999));
        assert_eq!(read(&message(Some(&shown(Duration::ZERO)))), expected(0));
        let long = message(Some(&shown(Duration::MAX)));
        assert_eq!(read(&long), expected(u64::MAX));

        let mut phone = browser(BASE_POINT, "My \"phone\" \\ <b>");
        phone.address = "https://buildbox.example.net".to_owned();
        let check = json!({ "type": "pairing", "pairing": {
            "state": "check", "address": "https://buildbox.example.net",
            "check_number": CHECK_OF_BASE, "suggested_name": "My \"phone\" \\ <b>",
        }});
        assert_eq!(read(&message(Some(&Shown::Check(&phone)))), check);
    }

    /// A pairing that ended with nobody paired has its notice, which says
    /// why. One that could not be saved does not say what failed: that is
    /// the log's. A pairing that paired a browser has none.
    #[test]
    fn a_pairing_that_paired_nobody_has_its_notice() {
        let said = |why| notice(&Ending::Unpaired(why)).unwrap();
        assert_eq!(
            said(Why::EXPIRED),
            "No browser was paired: the code expired."
        );
        assert_eq!(
            said(Why::UNANSWERED),
            "No browser was paired: nobody approved the browser within five minutes."
        );
        let failed = notice(&Ending::Failed("disk full at /home/jo".to_owned()));
        assert_eq!(failed.as_deref(), Some(NOT_SAVED));
        let phone = browser(BASE_POINT, "Phone");
        assert_eq!(notice(&Ending::Paired(phone)), None);
    }

    /// A `notice` holds its text and nothing else.
    #[test]
    fn a_notice_holds_its_text() {
        let expected = json!({ "type": "notice", "text": "a \"word\"" });
        assert_eq!(read(&noticed("a \"word\"")), expected);
    }
}
