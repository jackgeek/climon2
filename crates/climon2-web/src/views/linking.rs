//! What a web view asks of the relays (web view protocol, `relay_pair`,
//! `relay_edit`, `relay_disconnect`, `relay_reconnect` and
//! `relay_forget`). Each is asked of the thread that owns the monitor
//! library ([`crate::library`]), with the paired browser that asked, for
//! the record.
//!
//! A change has its `result` once that thread has answered, and nothing
//! more is read from the web view until then. A pairing may take as long
//! as a dial does, so other requests may come while it runs, and its
//! `result` follows when it has ended. A web view has one `relay_pair` at
//! a time: a second while the first runs is `busy`, asks nothing, and is
//! recorded as not begun.
use super::{Member, Open};
use crate::{
    asked::{Code, Refusal, Requests},
    hello::Message,
    linking::{Asked, Change, Done, Key, Linking, RelayEdit, RelayPair, UNDER_WAY, Who},
    showing::{Ask, Listed, Request},
    supplied::Supplied,
};

/// What `linking` asks of the library's thread for the paired browser
/// `browser`.
fn relays(browser: &Member, linking: Linking) -> Ask {
    let by = who(browser);
    Ask::Request(Request::Listed(Listed::Relay(Asked { by, linking })))
}

/// The number, the relay and the change of `message`, if it asks for a
/// change to a relay. The message back as an untaken one otherwise.
fn changes(message: Message) -> Result<(u64, Key, Change), Result<Message, bool>> {
    match message {
        Message::RelayEdit(RelayEdit {
            id,
            relay,
            name,
            address,
        }) => Ok((id, relay, Change::Edit { name, address })),
        other => changes_at_once(other),
    }
}

/// As [`changes`], of the messages that name a relay and nothing more.
fn changes_at_once(message: Message) -> Result<(u64, Key, Change), Result<Message, bool>> {
    match message {
        Message::RelayDisconnect { id, relay } => Ok((id, relay, Change::Disconnect)),
        Message::RelayReconnect { id, relay } => Ok((id, relay, Change::Reconnect)),
        Message::RelayForget { id, relay } => Ok((id, relay, Change::Forget)),
        other => Err(Ok(other)),
    }
}

/// The paired browser `browser`, as a record names it.
pub(super) fn who(browser: &Member) -> Who {
    Who {
        id: browser.paired.id(),
        name: browser.paired.browser.name.clone(),
    }
}

/// The record of a pairing that the web view of `browser` asked for
/// while its earlier one runs: it is not begun (resolution #1135,
/// "Records").
fn unpaired(browser: &Member) -> Done {
    Done {
        by: who(browser),
        did: "paired",
        relay: None,
        fingerprint: None,
        refused: Some(Supplied::new(UNDER_WAY)),
    }
}

impl Open {
    /// Takes `message` when it asks something of the relays. Gives
    /// whether it was taken, as an error, and otherwise the message back.
    pub(super) fn links(&mut self, message: Message, browser: &Member) -> Result<Message, bool> {
        let (id, relay, change) = match message {
            Message::RelayPair(pair) => return Err(self.pairs_relay(pair, browser)),
            other => match changes(other) {
                Ok(change) => change,
                Err(other) => return other,
            },
        };
        let linking = Linking::Relay(relay, change);
        Err(self.asks(id, relays(browser, linking)))
    }

    /// Takes the `relay_pair` `pair`. False for one that names both a
    /// relay and an address, and for a number that does not rise: neither
    /// asks anything.
    fn pairs_relay(&mut self, pair: RelayPair, browser: &Member) -> bool {
        let id = pair.id;
        let Some(linking) = pair.linking() else {
            return false;
        };
        if self.pairing.is_some() {
            let busy = Refusal {
                code: Code::Busy,
                text: Some(UNDER_WAY.to_owned()),
            };
            let answered = self.requests.answers(id, || Some(Err(busy)));
            if answered {
                self.shows.line().linked(unpaired(browser));
            }
            return answered;
        }
        let taken = self.requests.begins(id);
        if taken {
            self.pairing = Some(id);
            self.shows.line().ask(relays(browser, linking));
        }
        taken
    }

    /// The `result` of the `relay_pair` under way, once the library's
    /// thread has said what it came to.
    pub(super) fn paired(&mut self) -> Option<String> {
        let id = self.pairing?;
        let outcome = self.shows.line().paired(id)?;
        self.pairing = None;
        Some(Requests::finished(id, outcome))
    }
}

#[cfg(test)]
mod tests {
    // WLINK-03 and WLINK-04 of the web monitor acceptance documents, in the
    // crate: what of each request reaches the thread that owns the monitor
    // library, and what a web view is answered. Each expectation is written
    // from those rows, from resolution #1135 ("Pairing runs") and from the
    // web view protocol's pages of the five requests.
    use super::super::tests::{AT, Frame, Hall, quiet, set, told};
    use super::*;
    use crate::{
        library::Pin,
        linking::{Entered, Key, With},
        signin::tests::{HERE, paired_at},
    };
    use serde_json::{Value, json};
    use std::net::TcpStream;
    use tungstenite::{Message as Socket, WebSocket};

    type Browser = WebSocket<TcpStream>;

    fn sends(hall: &mut Hall, browser: &Browser, request: &Value) {
        let frame = Frame::text(request.to_string());
        hall.sent(browser.get_ref(), vec![frame], AT);
    }

    /// What the one web view asked of the library's thread since this was
    /// last read, but what it reports of itself.
    fn asks(hall: &Hall) -> Vec<Ask> {
        let asked = hall.lines.asked().into_iter();
        let asks = asked.flat_map(|asked| asked.asks);
        asks.filter(|ask| !matches!(ask, Ask::Report(_))).collect()
    }

    /// The paired browser of the web view that [`Hall::opened`] gives,
    /// under the browser ID that its key has.
    fn by() -> Who {
        Who {
            id: paired_at(HERE, "Phone").id(),
            name: Supplied::new("Phone"),
        }
    }

    fn asked(linking: Linking) -> Ask {
        let by = by();
        assert_eq!(by.id.len(), 8);
        Ask::Request(Request::Listed(Listed::Relay(Asked { by, linking })))
    }

    fn pair(id: u64, address: &str) -> Value {
        json!({ "type": "relay_pair", "id": id, "relay": null, "address": address, "pin": "1234-5678" })
    }

    fn pairing(id: u64, address: &str) -> Ask {
        asked(Linking::Pair {
            id,
            with: Some(With::New(address.to_owned())),
            pin: Entered(Pin::parse("12345678")),
        })
    }

    fn result(id: u64, error: Value) -> Value {
        json!({ "type": "result", "id": id, "error": error })
    }

    fn closed(browser: &mut Browser) -> u16 {
        let Socket::Close(Some(frame)) = browser.read().unwrap() else {
            panic!("no close");
        };
        u16::from(frame.code)
    }

    /// WLINK-04: each change reaches the library's thread as the web view
    /// made it, once, with the paired browser that asked by its name and
    /// its browser ID, and has its one `result` when the thread has
    /// answered.
    #[test]
    fn wlink_04_a_change_is_asked_once_with_its_browser_and_answered_once() {
        let key = "07".repeat(32);
        let relay = Key([7; 32]);
        let edit = Change::Edit {
            name: Some("desk".to_owned()),
            address: None,
        };
        let moved = Change::Edit {
            name: None,
            address: Some("desk.lan:7222".to_owned()),
        };
        for (request, change) in [
            (
                json!({ "type": "relay_edit", "relay": key, "name": "desk", "address": null }),
                edit,
            ),
            (
                json!({ "type": "relay_edit", "relay": key, "name": null, "address": "desk.lan:7222" }),
                moved,
            ),
            (
                json!({ "type": "relay_disconnect", "relay": key }),
                Change::Disconnect,
            ),
            (
                json!({ "type": "relay_reconnect", "relay": key }),
                Change::Reconnect,
            ),
            (
                json!({ "type": "relay_forget", "relay": key }),
                Change::Forget,
            ),
        ] {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            let view = hall.lines.asked()[0].view;
            let mut numbered = request.clone();
            numbered["id"] = json!(4);
            sends(&mut hall, &browser, &numbered);
            assert_eq!(asks(&hall), [asked(Linking::Relay(relay, change))]);
            assert!(quiet(browser.get_ref()), "its answer is awaited");
            let gone = Refusal {
                code: Code::Gone,
                text: Some("this relay is no longer remembered".to_owned()),
            };
            hall.lines.answer(view, Err(gone));
            hall.turn(&[false], AT);
            let error = json!({ "code": "gone", "text": "this relay is no longer remembered" });
            assert_eq!(told(&mut browser), result(4, error));
            // A number that does not rise is a violation, and asks nothing.
            sends(&mut hall, &browser, &numbered);
            assert_eq!(asks(&hall), []);
        }
    }

    /// WLINK-03: a `relay_pair` reaches the library's thread once, with its
    /// browser. Other requests are read and answered while the pairing
    /// runs. A second `relay_pair` meanwhile is `busy` at once and asks
    /// nothing. When the pairing has ended, its `result` holds what it
    /// gave, and another may be asked.
    #[test]
    fn wlink_03_a_pairing_runs_while_other_requests_are_answered() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let view = hall.lines.asked()[0].view;
        sends(&mut hall, &browser, &pair(3, "yak.lan:7222"));
        assert_eq!(asks(&hall), [pairing(3, "yak.lan:7222")]);
        assert!(quiet(browser.get_ref()), "it runs");
        hall.sent(browser.get_ref(), vec![set(4, "bell", json!(true))], AT);
        assert_eq!(told(&mut browser), result(4, Value::Null));
        assert_eq!(told(&mut browser)["type"], "preferences");
        sends(&mut hall, &browser, &pair(5, "desk.lan:7222"));
        let busy = json!({ "code": "busy", "text": "a pairing is already under way" });
        assert_eq!(told(&mut browser), result(5, busy));
        assert_eq!(asks(&hall), [], "the second asks nothing");
        // It is recorded all the same, as each pairing asked for is (RL).
        let refused = Done {
            by: by(),
            did: "paired",
            relay: None,
            fingerprint: None,
            refused: Some(Supplied::new("a pairing is already under way")),
        };
        assert_eq!(hall.lines.links(), [refused]);
        // What another request came to is not this one's.
        hall.lines.paired(view, 5, Ok(Vec::new()));
        hall.turn(&[false], AT);
        assert!(quiet(browser.get_ref()));
        let paired = vec![("name", json!("yak")), ("known", json!(false))];
        hall.lines.paired(view, 3, Ok(paired));
        hall.turn(&[false], AT);
        let done =
            json!({ "type": "result", "id": 3, "error": null, "name": "yak", "known": false });
        assert_eq!(told(&mut browser), done);
        hall.turn(&[false], AT);
        assert!(quiet(browser.get_ref()), "once");
        sends(&mut hall, &browser, &pair(6, "desk.lan:7222"));
        assert_eq!(asks(&hall), [pairing(6, "desk.lan:7222")]);
        let unreached = Refusal {
            code: Code::Unavailable,
            text: Some("cannot reach the relay".to_owned()),
        };
        hall.lines.paired(view, 6, Err(unreached));
        hall.turn(&[false], AT);
        let error = json!({ "code": "unavailable", "text": "cannot reach the relay" });
        assert_eq!(told(&mut browser), result(6, error));
    }

    /// WLINK-03: a `relay_pair` that names a remembered relay asks to pair
    /// with it again, and one that names neither a relay nor an address
    /// is asked as it is, for the library's thread to refuse. One that
    /// names both, and one whose number does not rise, is a protocol
    /// violation and asks nothing.
    #[test]
    fn wlink_03_a_pairing_names_an_address_or_a_relay_and_never_both() {
        let key = "07".repeat(32);
        let pin = || Entered(Pin::parse("12345678"));
        let said = |relay: Value, address: Value| json!({ "type": "relay_pair", "id": 3, "relay": relay, "address": address, "pin": "12345678" });
        for (request, with) in [
            (
                said(json!(key), json!(null)),
                Some(With::Again(Key([7; 32]))),
            ),
            (said(json!(null), json!(null)), None),
        ] {
            let mut hall = Hall::new();
            let browser = hall.opened();
            hall.lines.asked();
            sends(&mut hall, &browser, &request);
            let pair = Linking::Pair {
                id: 3,
                with,
                pin: pin(),
            };
            assert_eq!(asks(&hall), [asked(pair)]);
        }
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        hall.lines.asked();
        sends(
            &mut hall,
            &browser,
            &said(json!(key), json!("yak.lan:7222")),
        );
        assert_eq!(closed(&mut browser), 4007);
        assert_eq!(asks(&hall), []);
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        hall.lines.asked();
        hall.sent(browser.get_ref(), vec![set(3, "bell", json!(true))], AT);
        sends(&mut hall, &browser, &pair(3, "yak.lan:7222"));
        assert_eq!(told(&mut browser), result(3, Value::Null));
        assert_eq!(told(&mut browser)["type"], "preferences");
        assert_eq!(closed(&mut browser), 4007);
        assert_eq!(asks(&hall), []);
    }
}
