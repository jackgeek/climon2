//! What a web view asks of the key bindings of the home (web view protocol,
//! `binding_set`, `binding_remove` and `binding_reset`). There is one set of
//! them, so each change is every web view's: each is told the new `bindings`
//! after the web view that asked has its `result`. The monitor library checks
//! and saves the change ([`crate::library::Keys`]). A command that is none of
//! the library's is a protocol violation: a page has its commands from here.
use super::{News, Open};
use crate::hello::Message;

impl Open {
    /// Takes `message` when it changes the key bindings. Gives whether it
    /// was taken, as an error, and otherwise the message back.
    pub(super) fn binds(&mut self, message: Message, news: &mut News<'_>) -> Result<Message, bool> {
        let (requests, keys) = (&mut self.requests, &mut *news.keys);
        Err(match message {
            Message::BindingSet {
                id,
                command,
                key,
                replace,
            } => requests.answers(id, || keys.binds(&command, &key, replace)),
            Message::BindingRemove { id, command, key } => {
                requests.answers(id, || keys.removes(&command, &key))
            }
            Message::BindingReset { id, command } => {
                requests.answers(id, || keys.resets(command.as_deref()))
            }
            other => return Ok(other),
        })
    }
}

#[cfg(test)]
mod tests {
    // WKEY-03 and WKEY-04 of the web monitor acceptance documents, in the
    // crate: what a change of the keys comes to in every web view and in the
    // saved key bindings file. Each expectation is written from the web view
    // protocol's pages for the three requests and docs/tui/keyboard.md.
    use super::super::tests::{AT, FIRST, Frame, Hall, said, told};
    use crate::{
        hello::tests::HELLO,
        socket::tests::{browser, framed},
    };
    use climon2_core::layout::KEYBINDINGS;
    use climon2_test_term::give_up;
    use serde_json::{Value, json};
    use std::{fs, io::Write, net::TcpStream};
    use tungstenite::{Message as Socket, WebSocket};

    type Browser = WebSocket<TcpStream>;

    /// The web view of `browser` asks `request`.
    fn asks(hall: &mut Hall, browser: &Browser, request: &Value) {
        let frame = Frame::text(request.to_string());
        hall.sent(browser.get_ref(), vec![frame], AT);
    }

    /// The keys of the command `id` in the message `bindings`.
    fn keys<'a>(bindings: &'a Value, id: &str) -> Vec<&'a str> {
        let commands = bindings["commands"].as_array().unwrap();
        let command = commands.iter().find(|command| command["id"] == id);
        let keys = command.unwrap()["keys"].as_array().unwrap().iter();
        keys.map(|key| key["key"].as_str().unwrap()).collect()
    }

    fn set(id: u64, command: &str, key: &str, replace: bool) -> Value {
        json!({ "type": "binding_set", "id": id, "command": command, "key": key, "replace": replace })
    }

    fn result(id: u64, error: Value) -> Value {
        json!({ "type": "result", "id": id, "error": error })
    }

    fn file(hall: &Hall) -> String {
        fs::read_to_string(hall.home.path().join(KEYBINDINGS)).unwrap()
    }

    /// WKEY-03: a key that one web view binds is told to it after its
    /// `result`, and to another web view too, and the file holds it. One that
    /// another command has is refused with that command's ID and changes
    /// nothing, until it is to be replaced. A removed key and a reset are told
    /// the same way.
    #[test]
    fn wkey_03_a_change_is_every_web_views_and_the_files() {
        let mut hall = Hall::new();
        let mut one = hall.opened();
        let mut two = hall.signs_in();
        // It is a page of its own.
        let hello = Frame::text(HELLO.replace("eeff", "ee00"));
        two.write_all(&framed(vec![hello])).unwrap();
        give_up::wait_for("its hello", || hall.arrived(1).then_some(()));
        hall.turn(&[false, true], AT);
        let mut two = browser(two);
        assert_eq!(FIRST.map(|_| said(&mut two)), FIRST);
        let mut done = |hall: &mut Hall, request: Value| -> Value {
            asks(hall, &one, &request);
            assert_eq!(
                told(&mut one),
                result(request["id"].as_u64().unwrap(), Value::Null)
            );
            let bindings = told(&mut one);
            assert_eq!(bindings["type"], "bindings");
            hall.turn(&[false, false], AT);
            assert_eq!(told(&mut two), bindings);
            bindings
        };
        let bound = done(&mut hall, set(1, "exit", "Ctrl+A", false));
        assert_eq!(keys(&bound, "exit"), ["X", "Ctrl+A"]);
        assert!(
            file(&hall).contains("exit = [\"X\", \"Ctrl+A\"]"),
            "{}",
            file(&hall)
        );
        let taken = done(&mut hall, set(2, "exit", "Ctrl+S", true));
        assert_eq!(keys(&taken, "exit"), ["X", "Ctrl+S"]);
        assert_eq!(keys(&taken, "sessions.focus"), [""; 0]);
        let remove = json!({ "type": "binding_remove", "id": 3, "command": "exit", "key": "X" });
        assert_eq!(keys(&done(&mut hall, remove), "exit"), ["Ctrl+S"]);
        let reset = json!({ "type": "binding_reset", "id": 4, "command": "exit" });
        assert_eq!(keys(&done(&mut hall, reset), "exit"), ["X"]);
        done(&mut hall, set(5, "palette", "Ctrl+A", false));
        let every = json!({ "type": "binding_reset", "id": 6, "command": null });
        assert_eq!(keys(&done(&mut hall, every), "palette"), ["Ctrl+P"]);
        assert!(!file(&hall).contains("palette"), "{}", file(&hall));
    }

    /// WKEY-03: a key that another command has, and one that no command may
    /// have, change nothing: their web view has the `result` and no
    /// `bindings`.
    #[test]
    fn wkey_03_a_refused_key_changes_nothing() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        for (id, key, code, text) in [
            (1, "Ctrl+S", "conflict", "sessions.focus"),
            (2, "Tab", "invalid", "Tab moves between areas"),
            (3, "Shift+Tab", "invalid", "Shift+Tab moves between areas"),
            (4, "F5", "invalid", "The monitor cannot bind this key"),
            (5, "Ctrl+5", "invalid", "This is the prefix"),
            (6, "Ctrl+I", "invalid", "Ctrl+I is Tab"),
        ] {
            asks(&mut hall, &browser, &set(id, "exit", key, false));
            let error = json!({ "code": code, "text": text });
            assert_eq!(told(&mut browser), result(id, error));
        }
        asks(&mut hall, &browser, &json!({ "type": "ping" }));
        assert_eq!(told(&mut browser)["type"], "pong", "and no bindings");
        assert!(!hall.home.path().join(KEYBINDINGS).exists());
    }

    /// A command that the library does not have closes the connection as a
    /// protocol violation, in each of the three.
    #[test]
    fn a_command_that_is_none_is_a_protocol_violation() {
        for request in [
            set(1, "web.compose", "Ctrl+A", false),
            json!({ "type": "binding_remove", "id": 1, "command": "other", "key": "X" }),
            json!({ "type": "binding_reset", "id": 1, "command": "other" }),
        ] {
            let mut hall = Hall::new();
            let mut browser = hall.opened();
            asks(&mut hall, &browser, &request);
            let Socket::Close(Some(frame)) = browser.read().unwrap() else {
                panic!("no close");
            };
            assert_eq!(u16::from(frame.code), 4007);
        }
    }
}
