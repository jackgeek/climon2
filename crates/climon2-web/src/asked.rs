//! The requests of one web view (web view protocol, Requests and Errors):
//! the rule every request follows, whatever it asks.
//!
//! A request carries a number that is above that of every request before
//! it on its connection. It is answered by exactly one `result`, which
//! says that it was done or names why not with one [`Code`] of a closed
//! list. A request whose number does not rise, or that asks what the
//! protocol does not allow, is a protocol violation: nothing of it is
//! done and it has no `result`, because its connection is closed.
//!
//! Each request is taken by [`Requests::answers`], or by
//! [`Requests::gives`] when its `result` holds something of its own:
//! then the request names each field its `result` may hold, and a
//! `result` holds no other. One whose answer comes later is taken by
//! [`Requests::awaits`], and one that goes on over several messages by
//! [`Requests::begins`]. One that gives more than one message holds goes on
//! ([`Requests::goes_on`]) until [`Requests::finished`], or until a later
//! request takes its place ([`Requests::replaced`]). No `result` is made anywhere else. What a request
//! does is its own module's to say.
use serde::Serialize;
use serde_json::{Value, json};

/// Why a request was not done: the protocol's Errors, and no other.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Code {
    Gone,
    Unavailable,
    Invalid,
    Conflict,
    Busy,
    NotSaved,
    NoRoom,
    Full,
    PushHost,
    NoCopy,
    Ended,
    Unreachable,
    NotArrived,
    TooLarge,
    NotText,
    Abandoned,
}

/// A request that was not done.
#[derive(Debug, Eq, PartialEq, Serialize)]
pub(crate) struct Refusal {
    pub(crate) code: Code,
    /// Why, in words, when the reason came from the monitor library, a
    /// relay or the serving machine.
    pub(crate) text: Option<String>,
}

/// What a request came to.
pub(crate) type Answer = Result<(), Refusal>;

/// A field that the `result` of one request has besides those of every
/// `result`, which the request's page names: its name and its value.
pub(crate) type Field = (&'static str, Value);

/// The requests of one web view so far.
#[derive(Debug, Default)]
pub(crate) struct Requests {
    /// The number of the last one.
    last: Option<u64>,
    /// The `result` of the last one while it is still to be said.
    result: Option<String>,
    /// The number of the one whose answer is not known yet.
    awaited: Option<u64>,
}

impl Requests {
    /// Takes the request with the number `id`: `act` does what it asks
    /// and says what that came to, or nothing when the protocol does not
    /// allow what it asks. The request then has its one `result` to
    /// come. False for a protocol violation: `id` is not above the number
    /// of the request before, in which case `act` is not called, or `act`
    /// said nothing.
    pub(crate) fn answers(&mut self, id: u64, act: impl FnOnce() -> Option<Answer>) -> bool {
        self.takes(id, || Some((act()?, Vec::new())))
    }

    /// As [`Self::answers`], for a request that gives something when it
    /// is done: its `result` then holds the fields `names` too, each with
    /// the value `act` gave for it, and no other.
    pub(crate) fn gives<const N: usize>(
        &mut self,
        id: u64,
        names: [&'static str; N],
        act: impl FnOnce() -> Option<Result<[Value; N], Refusal>>,
    ) -> bool {
        self.takes(id, || {
            Some(match act()? {
                Ok(values) => (Ok(()), names.into_iter().zip(values).collect()),
                Err(refusal) => (Err(refusal), Vec::new()),
            })
        })
    }

    /// Takes the request `id`, which `act` does: what it came to, and the
    /// fields its `result` holds besides.
    fn takes(&mut self, id: u64, act: impl FnOnce() -> Option<(Answer, Vec<Field>)>) -> bool {
        let rises = self.last.is_none_or(|last| id > last);
        let Some((answer, fields)) = rises.then(act).flatten() else {
            return false;
        };
        self.last = Some(id);
        self.result = Some(result(id, &answer, fields));
        true
    }

    /// Takes the request with the number `id`, whose answer comes later
    /// ([`Self::settles`]): until then it has its one `result` to come.
    /// False for a protocol violation: `id` is not above the number of the
    /// request before.
    pub(crate) fn awaits(&mut self, id: u64) -> bool {
        let begun = self.begins(id);
        if begun {
            self.ends(id);
        }
        begun
    }

    /// Takes the request with the number `id`, which goes on in messages
    /// that follow: other requests may come between them. False for a
    /// protocol violation, as in [`Self::awaits`].
    pub(crate) fn begins(&mut self, id: u64) -> bool {
        let rises = self.last.is_none_or(|last| id > last);
        if rises {
            self.last = Some(id);
        }
        rises
    }

    /// The last message of the request `id`, which was taken with
    /// [`Self::begins`], has come: from now on its answer is awaited.
    pub(crate) fn ends(&mut self, id: u64) {
        self.awaited = Some(id);
    }

    /// Whether what a request came to is awaited.
    pub(crate) fn is_awaiting(&self) -> bool {
        self.awaited.is_some()
    }

    /// The request whose answer is awaited came to `answer`. With none
    /// such, nothing is said.
    pub(crate) fn settles(&mut self, answer: &Answer) {
        let id = self.awaited.take();
        self.result = id.map(|id| result(id, answer, Vec::new()));
    }

    /// The request whose answer was awaited goes on: it is answered by
    /// [`Self::finished`] once what it gives has all gone. Other requests
    /// may come meanwhile.
    pub(crate) fn goes_on(&mut self) {
        self.awaited = None;
    }

    /// The `result` of the request `id`, which went on
    /// ([`Self::goes_on`], or [`Self::begins`] alone) and `came` to this:
    /// to the fields of its own when it was done.
    pub(crate) fn finished(id: u64, came: Result<Vec<Field>, Refusal>) -> String {
        match came {
            Ok(fields) => result(id, &Ok(()), fields),
            Err(refusal) => result(id, &Err(refusal), Vec::new()),
        }
    }

    /// The request `id`, which went on, is over because a later request
    /// took its place, and `came` to this. Its `result` is said before
    /// anything more is read from the web view, so no more than one such
    /// waits. It is called as a request is read, when no other `result`
    /// is still to be said.
    pub(crate) fn replaced(&mut self, id: u64, came: Result<Vec<Field>, Refusal>) {
        self.result = Some(Self::finished(id, came));
    }

    /// Whether a `result` is still to be said.
    pub(crate) fn owes(&self) -> bool {
        self.result.is_some() || self.is_awaiting()
    }

    /// The `result` that is still to be said, which is said from now on.
    pub(crate) fn result(&mut self) -> Option<String> {
        self.result.take()
    }
}

/// The `result` of the request `id` that came to `answer`, with the
/// `fields` the request gives. A field never takes the place of what
/// every `result` holds.
fn result(id: u64, answer: &Answer, fields: Vec<Field>) -> String {
    let mut result = json!({ "type": "result", "id": id, "error": answer.as_ref().err() });
    for (name, value) in fields {
        if result.get(name).is_none() {
            result[name] = value;
        }
    }
    result.to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    // Each expectation is written from the web view protocol's Requests
    // and Errors sections and the acceptance documents' WMSG-02 and
    // WMSG-03.
    use super::*;
    use serde_json::Value;

    /// Every code, with its word in the protocol.
    pub(crate) const CODES: [(Code, &str); 16] = [
        (Code::Gone, "gone"),
        (Code::Unavailable, "unavailable"),
        (Code::Invalid, "invalid"),
        (Code::Conflict, "conflict"),
        (Code::Busy, "busy"),
        (Code::NotSaved, "not_saved"),
        (Code::NoRoom, "no_room"),
        (Code::Full, "full"),
        (Code::PushHost, "push_host"),
        (Code::NoCopy, "no_copy"),
        (Code::Ended, "ended"),
        (Code::Unreachable, "unreachable"),
        (Code::NotArrived, "not_arrived"),
        (Code::TooLarge, "too_large"),
        (Code::NotText, "not_text"),
        (Code::Abandoned, "abandoned"),
    ];

    /// The `result` that `requests` has still to say.
    fn said(requests: &mut Requests) -> Value {
        serde_json::from_str(&requests.result().unwrap()).unwrap()
    }

    /// WMSG-03 (B): a request that was done has one `result` with its
    /// number and no error, and it is said once.
    #[test]
    fn wmsg_03_a_request_has_exactly_one_result() {
        let mut requests = Requests::default();
        assert!(!requests.owes());
        assert_eq!(requests.result(), None);
        assert!(requests.answers(7, || Some(Ok(()))));
        assert!(requests.owes());
        let result = json!({ "type": "result", "id": 7, "error": null });
        assert_eq!(said(&mut requests), result);
        assert!(!requests.owes());
        assert_eq!(requests.result(), None);
    }

    /// WMSG-03 (B): a request that was not done has one `result` with
    /// its number and an error of the closed list, each code under the
    /// protocol's word for it, with the reason in words or null.
    #[test]
    fn wmsg_03_a_refusal_names_a_code_of_the_closed_list() {
        let mut requests = Requests::default();
        for (id, (code, word)) in (0..).zip(CODES) {
            let text = (id % 2 == 0).then(|| format!("why {id}"));
            let refusal = Refusal {
                code,
                text: text.clone(),
            };
            assert!(requests.answers(id, || Some(Err(refusal))));
            let error = json!({ "code": word, "text": text });
            let result = json!({ "type": "result", "id": id, "error": error });
            assert_eq!(said(&mut requests), result);
        }
    }

    /// A request that gives something has it in its one `result`, beside
    /// what every `result` holds and never in its place. One that was
    /// not done gives nothing.
    #[test]
    fn wmsg_03_a_result_holds_what_its_request_gives() {
        let mut requests = Requests::default();
        assert!(requests.gives(2, ["key"], || Some(Ok([json!("BA1H")]))));
        let result = json!({ "type": "result", "id": 2, "error": null, "key": "BA1H" });
        assert_eq!(said(&mut requests), result);
        for taken in ["type", "id", "error"] {
            assert!(requests.gives(3, [taken, "more"], || Some(Ok([json!("x"), json!(1)]))));
            let result = json!({ "type": "result", "id": 3, "error": null, "more": 1 });
            assert_eq!(said(&mut requests), result, "{taken}");
            requests = Requests::default();
        }
        // Several fields, each under its own name, of any JSON value.
        let given = || Some(Ok([json!("a"), json!(["b", "c"]), json!(null)]));
        assert!(requests.gives(3, ["one", "two", "three"], given));
        let result = json!({ "type": "result", "id": 3, "error": null, "one": "a",
            "two": ["b", "c"], "three": null });
        assert_eq!(said(&mut requests), result);
        let refusal = || Refusal {
            code: Code::Unavailable,
            text: Some("why".to_owned()),
        };
        assert!(requests.gives(4, ["key"], || Some(Err(refusal()))));
        let error = json!({ "code": "unavailable", "text": "why" });
        let result = json!({ "type": "result", "id": 4, "error": error });
        assert_eq!(said(&mut requests), result);
        // The rule of all requests holds for it.
        assert!(!requests.gives(4, ["key"], || Some(Ok([json!("")]))));
        assert!(!requests.gives(9, ["key"], || None));
        assert!(!requests.owes());
        assert!(requests.gives(5, ["key"], || Some(Ok([json!("")]))));
    }

    /// A request whose answer comes later owes its one `result` from the
    /// moment it is taken, and says it once the answer is there. It is
    /// held to the rule of all requests, and the next request to it.
    #[test]
    fn wmsg_03_a_request_that_is_answered_later_has_exactly_one_result() {
        let mut requests = Requests::default();
        assert!(!requests.is_awaiting());
        // An answer to nothing says nothing.
        requests.settles(&Ok(()));
        assert!(!requests.owes());
        assert!(requests.awaits(0), "the first may have any number");
        assert!(requests.owes() && requests.is_awaiting());
        assert_eq!(requests.result(), None, "there is no answer yet");
        assert!(requests.owes());
        let gone = Refusal {
            code: Code::Gone,
            text: None,
        };
        requests.settles(&Err(gone));
        assert!(requests.owes() && !requests.is_awaiting());
        let error = json!({ "code": "gone", "text": null });
        let result = json!({ "type": "result", "id": 0, "error": error });
        assert_eq!(said(&mut requests), result);
        assert!(!requests.owes());
        // A second answer to it says nothing more.
        requests.settles(&Ok(()));
        assert!(!requests.owes());
        assert_eq!(requests.result(), None);

        for wrong in [0, 4] {
            let mut requests = Requests::default();
            assert!(requests.answers(4, || Some(Ok(()))));
            requests.result();
            assert!(!requests.awaits(wrong), "{wrong}");
            assert!(!requests.owes() && !requests.is_awaiting(), "{wrong}");
        }
        assert!(requests.awaits(5));
        requests.settles(&Ok(()));
        let result = json!({ "type": "result", "id": 5, "error": null });
        assert_eq!(said(&mut requests), result);
        assert!(!requests.answers(5, || Some(Ok(()))), "5 was a request");
        assert!(requests.awaits(u64::MAX));
    }

    /// A request that goes on over several messages owes its `result` only
    /// once it is whole. Meanwhile other requests are taken and answered,
    /// each under its own number, and the rule of all requests holds.
    #[test]
    fn wmsg_03_a_request_in_parts_is_answered_under_its_own_number() {
        let mut requests = Requests::default();
        assert!(requests.begins(3));
        assert!(!requests.owes() && !requests.is_awaiting());
        assert!(!requests.begins(3) && !requests.awaits(2));
        assert!(requests.answers(4, || Some(Ok(()))));
        assert_eq!(said(&mut requests)["id"], 4);
        requests.ends(3);
        assert!(requests.owes() && requests.is_awaiting());
        requests.settles(&Ok(()));
        let result = json!({ "type": "result", "id": 3, "error": null });
        assert_eq!(said(&mut requests), result);
        assert!(!requests.owes());
        assert!(!requests.begins(4), "4 was a request");
        assert!(requests.begins(5));
    }

    /// The codes are the protocol's own: the Errors table of its
    /// document lists exactly these, in this order.
    #[test]
    fn the_codes_are_those_of_the_protocols_errors_table() {
        let document = include_str!("../../../docs/for-humans/protocol/web-view/README.md");
        let (_, errors) = document.split_once("\n## Errors\n").unwrap();
        let (errors, _) = errors.split_once("\n## ").unwrap();
        let rows = errors.lines().filter_map(|line| line.strip_prefix("| `"));
        let listed: Vec<&str> = rows.map(|row| row.split_once('`').unwrap().0).collect();
        assert_eq!(listed, CODES.map(|(_, word)| word));
    }

    /// WMSG-02 (B): the first request may have any number, and each one
    /// after it a number above the last, by one or by more. One whose
    /// number is the last one's or below it is a violation: what it asks
    /// is not done, and it has no `result`.
    #[test]
    fn wmsg_02_a_request_number_that_does_not_rise_is_a_violation() {
        for first in [0, 5, u64::MAX - 1] {
            let mut requests = Requests::default();
            assert!(requests.answers(first, || Some(Ok(()))), "{first}");
            assert_eq!(said(&mut requests)["id"], first);
            let mut done = 0;
            for wrong in [first, first.saturating_sub(1), 0] {
                assert!(!requests.answers(wrong, || {
                    done += 1;
                    Some(Ok(()))
                }));
                assert!(!requests.owes(), "{first} then {wrong}");
            }
            assert_eq!(done, 0, "nothing of it is done");
            assert!(requests.answers(first + 1, || Some(Ok(()))));
            assert_eq!(said(&mut requests)["id"], first + 1);
        }
        let mut requests = Requests::default();
        assert!(requests.answers(3, || Some(Ok(()))));
        assert!(requests.answers(1000, || Some(Ok(()))), "by more than one");
        assert!(!requests.answers(999, || Some(Ok(()))));
    }

    /// WMSG-02 (B): a request that asks what the protocol does not allow
    /// is a violation, has no `result` and does not count as the request
    /// before the next.
    #[test]
    fn wmsg_02_a_request_that_asks_what_is_not_allowed_is_a_violation() {
        let mut requests = Requests::default();
        assert!(requests.answers(4, || Some(Ok(()))));
        assert_eq!(said(&mut requests)["id"], 4);
        assert!(!requests.answers(9, || None));
        assert!(!requests.owes());
        assert!(requests.answers(5, || Some(Ok(()))), "9 was no request");
    }
}
