//! PRM-04 and PRM-06 (Host, #2402): the keys typed at an open prompt.
//! Enter sends the line or dismisses the message, Escape backs out, and no
//! key of several bytes is taken for either.
use crate::prompts::{answers, open};
use climon2_plugin_host::{Entry, LONGEST_ANSWER, Reply};
use serde_json::{Value, json};

/// The open prompt of a loaded plugin, and what is typed at it.
struct Typing {
    harness: crate::support::harness::Harness,
    prompt: climon2_plugin_host::Prompt,
    entry: Entry,
}

impl Typing {
    fn at(method: &str, params: &Value) -> Self {
        let (harness, prompt) = open(method, params);
        let entry = Entry::new(&prompt);
        Self {
            harness,
            prompt,
            entry,
        }
    }

    fn ask(hidden: bool) -> Self {
        Self::at("ask", &json!({"text": "Passphrase?", "hidden": hidden}))
    }

    fn show() -> Self {
        Self::at("show", &json!({"text": "Sign in."}))
    }

    /// Types `bytes`, which reply to nothing yet.
    fn more(&mut self, bytes: &[u8]) -> &mut Self {
        assert!(self.entry.typed(bytes).is_none(), "{bytes:?}");
        self
    }

    /// The answer the plugin is handed once Enter is typed.
    fn sent(mut self) -> String {
        let reply = self.entry.typed(b"\r").expect("Enter replies");
        assert!(matches!(reply, Reply::Line(_)));
        assert!(self.harness.host.answer(self.prompt.number(), reply));
        let answered = answers(&self.harness).pop().unwrap();
        let answered: Value = serde_json::from_str(&answered).unwrap();
        answered["result"]["answer"].as_str().unwrap().to_owned()
    }
}

#[test]
fn prm_04_enter_sends_the_line_as_it_was_typed() {
    for hidden in [false, true] {
        let mut typing = Typing::ask(hidden);
        typing.more(b"s3cret").more("λ 日".as_bytes());
        assert_eq!(typing.sent(), "s3cretλ 日");
    }
    assert_eq!(Typing::ask(false).sent(), "", "an empty line is an answer");
}

/// PRM-06: of a hidden answer a surface can draw only the length.
#[test]
fn prm_06_a_hidden_answer_is_shown_as_one_dot_for_each_character() {
    let mut hidden = Typing::ask(true);
    hidden.more("s3 λ".as_bytes());
    assert_eq!(hidden.entry.shown(), "••••");
    let mut plain = Typing::ask(false);
    plain.more("s3 λ".as_bytes());
    assert_eq!(plain.entry.shown(), "s3 λ");
}

#[test]
fn prm_04_backspace_takes_the_last_character_back() {
    let mut typing = Typing::ask(false);
    typing.more("ab日\u{7f}".as_bytes());
    assert_eq!(typing.entry.shown(), "ab");
    typing.more(b"c\x08\x08d");
    assert_eq!(typing.sent(), "ad");
    let mut empty = Typing::ask(false);
    empty.more(b"\x7f");
    assert_eq!(empty.sent(), "");
}

/// A character may be cut between two reads. Bytes that are no character,
/// and control characters, are not text.
#[test]
fn a_character_cut_between_two_reads_is_whole_and_what_is_no_text_is_dropped() {
    let mut typing = Typing::ask(false);
    let [first, rest @ ..] = "é".as_bytes() else {
        unreachable!()
    };
    typing.more(&[*first]);
    assert_eq!(typing.entry.shown(), "");
    typing.more(rest).more(b"a\xffb\tc\x01");
    assert_eq!(typing.sent(), "éabc");
}

/// PRM-04: a paste of several lines answers this prompt with its first
/// line, and nothing of the rest reaches the plugin.
#[test]
fn prm_04_a_paste_of_several_lines_sends_only_the_first() {
    let mut typing = Typing::ask(false);
    let reply = typing.entry.typed(b"yes\nno\n").unwrap();
    assert!(typing.harness.host.answer(typing.prompt.number(), reply));
    let answered = answers(&typing.harness);
    assert_eq!(answered.len(), 1);
    assert!(answered[0].contains("{\"answer\":\"yes\"}"), "{answered:?}");
}

#[test]
fn an_answer_takes_no_more_than_the_longest_line() {
    let mut typing = Typing::ask(true);
    typing.more("é".repeat(LONGEST_ANSWER + 1).as_bytes());
    assert_eq!(typing.sent(), "é".repeat(LONGEST_ANSWER));
}

/// PRM-04: Escape cancels either kind, once nothing follows it that would
/// make it another key.
#[test]
fn prm_04_escape_alone_backs_out() {
    for mut typing in [Typing::ask(true), Typing::show()] {
        assert!(typing.entry.paused().is_none(), "nothing was typed");
        typing.more(b"a\x1b");
        assert!(matches!(typing.entry.paused(), Some(Reply::Cancelled)));
        assert!(typing.entry.paused().is_none(), "once");
    }
}

/// An arrow, a function key and Alt with a letter each begin with an
/// Escape. They back out of nothing and add nothing, whole or cut anywhere.
#[test]
fn prm_04_a_key_that_begins_with_escape_does_nothing() {
    for key in [
        "\x1b[A",
        "\x1b[1;5C",
        "\x1b[15~",
        "\x1bOP",
        "\x1bx",
        "\x1b\x1b[B",
    ] {
        let mut whole = Typing::ask(false);
        whole.more(format!("a{key}b").as_bytes());
        assert!(whole.entry.paused().is_none(), "{key:?}");
        assert_eq!(whole.sent(), "ab", "{key:?}");
        let mut cut = Typing::ask(false);
        for byte in key.bytes() {
            cut.more(&[byte]);
        }
        assert!(cut.entry.paused().is_none(), "{key:?}");
        assert_eq!(cut.sent(), "", "{key:?}");
    }
}

/// A sequence that never ends holds up nothing typed after a pause.
#[test]
fn an_unfinished_key_is_forgotten_after_a_pause() {
    for start in ["\x1b[", "\x1bO", "\x1b[1;"] {
        let mut typing = Typing::ask(false);
        typing.more(start.as_bytes());
        assert!(typing.entry.paused().is_none(), "{start:?}");
        typing.more(b"y");
        assert_eq!(typing.sent(), "y", "{start:?}");
    }
}

/// PRM-04: a `show` takes no text. Enter dismisses it.
#[test]
fn prm_04_enter_dismisses_a_message() {
    for enter in [b"\r", b"\n"] {
        let mut typing = Typing::show();
        typing.more(b"abc\x7f");
        assert_eq!(typing.entry.shown(), "");
        assert!(matches!(typing.entry.typed(enter), Some(Reply::Dismissed)));
    }
}

/// PRM-03 (#2409): a surface that reads the keys itself gives text, of
/// which nothing is a key, takes a character back and enters the line.
#[test]
fn prm_03_text_given_whole_is_an_answer_and_holds_no_key() {
    let mut typing = Typing::ask(true);
    typing.entry.text("s3\r\n\x1b\u{7f}λ日");
    assert_eq!(typing.entry.shown(), "••••");
    typing.entry.erase();
    let reply = typing.entry.entered().unwrap();
    assert!(typing.harness.host.answer(typing.prompt.number(), reply));
    let answered = answers(&typing.harness).pop().unwrap();
    let answered: Value = serde_json::from_str(&answered).unwrap();
    assert_eq!(answered["result"]["answer"], "s3λ");
    let mut show = Typing::show();
    show.entry.text("s");
    assert_eq!(show.entry.shown(), "");
    assert!(matches!(show.entry.entered(), Some(Reply::Dismissed)));
}
