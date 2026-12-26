//! Prompts, line by line: what a transport's `show` and `ask` put on the
//! wire, and what it is told of the host's answer. No pipes, no clock.
use climon2_plugin_base::{
    Address, Code, End, Event, Host, Next, Options, Passcode, Plugin, Prompt, Reply, Serving,
    Session, Show, State, Transport, Trouble, Typing,
};
use serde_json::{Value, json};
use std::time::Duration;

const NOW: Duration = Duration::from_millis(86_400_123);

const PROMPTER: Plugin = Plugin {
    name: "prompter",
    web: false,
    link: &[End::Hub],
    options: &[],
};

const ADDRESS: &str = "https://login.example/a/1b2c3d?next=1#top";

/// It prompts as the address of a `resolve` says, withdraws the prompt
/// whose number the label is, and says what it is told of each.
struct Prompter {
    sent: Vec<Prompt>,
}

impl Prompter {
    fn prompt(&mut self, words: &str, host: &mut Host) -> Option<Prompt> {
        let show = |text: &str| Show {
            text: text.to_owned(),
            address: None,
            code: None,
        };
        Some(match words {
            "show" => host.show(&show("Read this.")),
            "sign-in" => host.show(&Show {
                address: Address::parse(ADDRESS),
                code: Passcode::parse("ABCD-1234"),
                ..show("Sign in.")
            }),
            "hidden" => host.ask("A token?", Typing::Hidden),
            "seen" => host.ask("A name?", Typing::Seen),
            _ => return None,
        })
    }
}

impl Transport for Prompter {
    fn new(_: Serving, _: Options) -> Result<Self, String> {
        Ok(Self { sent: Vec::new() })
    }

    fn turn(&mut self, _: Duration, event: Event, host: &mut Host) {
        match event {
            Event::Resolve(asked) => {
                if let Some(prompt) = self.prompt(&asked.address, host) {
                    self.sent.push(prompt);
                } else {
                    host.withdraw(self.sent[asked.label.parse::<usize>().unwrap()]);
                }
            }
            Event::Answered { prompt, reply } => {
                let nth = self.sent.iter().position(|sent| *sent == prompt).unwrap();
                let typed = match &reply {
                    Reply::Typed(line) => line.expose(),
                    _ => "",
                };
                let told = format!("{nth} {reply:?} {typed}");
                host.state(&State::Retrying(Trouble::new(Code::Internal, told)));
            }
            _ => {}
        }
    }

    fn wakes(&self) -> Option<Duration> {
        None
    }
}

struct Exchange {
    session: Session<Prompter>,
    asked: i64,
}

impl Exchange {
    fn started() -> Self {
        let mut exchange = Self {
            session: Session::new(&PROMPTER),
            asked: 100,
        };
        let hello = json!({"versions": [1], "role": "link", "end": "hub"});
        exchange.asks("hello", hello);
        exchange.asks("start", json!({"options": {}}));
        exchange
    }

    fn hears(&mut self, line: &Value) -> Vec<Value> {
        let next = self.session.hear(NOW, line.to_string().as_bytes());
        assert_eq!(next, Ok(Next::Goes));
        let said = String::from_utf8(self.session.said()).unwrap();
        let lines = said.lines();
        lines
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn asks(&mut self, method: &str, params: Value) -> Vec<Value> {
        self.asked += 1;
        self.hears(&json!({"jsonrpc": "2.0", "id": self.asked, "method": method, "params": params}))
    }

    /// Has the transport prompt as `words` say, or withdraw the prompt
    /// `nth`. Gives what it said.
    fn does(&mut self, words: &str, nth: usize) -> Vec<Value> {
        let asked = json!({"relay": "5f0c", "address": words, "label": nth.to_string()});
        self.asks("resolve", asked)
    }

    /// What the transport says it was told of the host's `answer` to the
    /// request `id`.
    fn answered(&mut self, id: i64, mut answer: Value) -> Vec<String> {
        answer["jsonrpc"] = "2.0".into();
        answer["id"] = id.into();
        let said = self.hears(&answer).into_iter();
        said.map(|said| said["params"]["message"].as_str().unwrap().to_owned())
            .collect()
    }
}

fn request(id: i64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn done() -> Value {
    json!({"jsonrpc": "2.0", "method": "prompt-done"})
}

fn error(code: &str) -> Value {
    json!({"error": {"code": -32000, "message": "words", "data": {"code": code}}})
}

/// PRM-01's lines, from the plugin's side: each field as the contract
/// names it, `hidden` always said, and ids that count up from 1.
#[test]
fn a_show_and_an_ask_are_requests_in_the_contracts_words() {
    let mut exchange = Exchange::started();
    let show = request(1, "show", json!({"text": "Read this."}));
    assert_eq!(exchange.does("show", 0), [show]);
    assert_eq!(
        exchange.answered(1, json!({"result": {}})),
        ["0 Dismissed "]
    );
    let sign_in = json!({"text": "Sign in.", "url": ADDRESS, "code": "ABCD-1234"});
    assert_eq!(exchange.does("sign-in", 0), [request(2, "show", sign_in)]);
    exchange.answered(2, json!({"result": {}}));
    let hidden = json!({"text": "A token?", "hidden": true});
    assert_eq!(exchange.does("hidden", 0), [request(3, "ask", hidden)]);
    exchange.answered(3, error("cancelled"));
    let seen = json!({"text": "A name?", "hidden": false});
    assert_eq!(exchange.does("seen", 0), [request(4, "ask", seen)]);
}

#[test]
fn the_transport_is_told_what_became_of_its_prompt() {
    let line = |answer: Value| json!({"result": {"answer": answer}});
    for (words, answer, told) in [
        ("show", json!({"result": {}}), "0 Dismissed "),
        ("show", json!({"result": {"more": 1}}), "0 Dismissed "),
        ("show", json!({"result": null}), "0 Refused "),
        ("show", json!({}), "0 Refused "),
        ("show", error("cancelled"), "0 Cancelled "),
        ("show", error("unsupported"), "0 Unsupported "),
        ("show", error("not-ready"), "0 Refused "),
        ("show", error("internal"), "0 Refused "),
        ("show", error("later"), "0 Refused "),
        ("show", json!({"error": {"code": -32602}}), "0 Refused "),
        ("show", json!({"error": "no", "result": {}}), "0 Refused "),
        // What was typed is the line, and is in no debug text.
        (
            "hidden",
            line(json!("2abc DEF")),
            "0 Typed(hidden) 2abc DEF",
        ),
        ("seen", line(json!("")), "0 Typed(hidden) "),
        ("seen", line(json!(7)), "0 Refused "),
        ("seen", json!({"result": {}}), "0 Refused "),
        ("seen", json!({"result": "line"}), "0 Refused "),
        ("hidden", error("cancelled"), "0 Cancelled "),
        ("hidden", error("unsupported"), "0 Unsupported "),
    ] {
        let mut exchange = Exchange::started();
        exchange.does(words, 0);
        assert_eq!(exchange.answered(1, answer.clone()), [told], "{answer}");
        // Every request has one answer: a second is nothing.
        assert_eq!(exchange.answered(1, answer), [] as [&str; 0]);
    }
}

/// `prompt-done` withdraws the open prompt, and the host's answer to a
/// prompt that was withdrawn is not told.
#[test]
fn a_withdrawn_prompt_is_done_and_nothing_more_is_told_of_it() {
    let mut exchange = Exchange::started();
    exchange.does("show", 0);
    assert_eq!(exchange.does("", 0), [done()]);
    // Withdrawn already: nothing is said twice.
    assert_eq!(exchange.does("", 0), [] as [Value; 0]);
    assert_eq!(exchange.answered(1, error("cancelled")), [] as [&str; 0]);
    // The next may follow at once, and an old answer is not taken for its.
    assert_eq!(exchange.does("hidden", 0).len(), 1);
    assert_eq!(exchange.answered(1, json!({"result": {}})), [] as [&str; 0]);
    let typed = json!({"result": {"answer": "line"}});
    assert_eq!(exchange.answered(2, typed), ["1 Typed(hidden) line"]);
    // Answered already: there is nothing to withdraw.
    assert_eq!(exchange.does("", 1), [] as [Value; 0]);
}

/// A plugin has one prompt: the next withdraws the one that is open.
#[test]
fn a_new_prompt_takes_the_place_of_the_open_one() {
    let mut exchange = Exchange::started();
    exchange.does("show", 0);
    let said = exchange.does("seen", 0);
    let seen = json!({"text": "A name?", "hidden": false});
    assert_eq!(said, [done(), request(2, "ask", seen)]);
    // The first is over: withdrawing it does not withdraw the second.
    assert_eq!(exchange.does("", 0), [] as [Value; 0]);
    assert_eq!(exchange.answered(1, error("cancelled")), [] as [&str; 0]);
    assert_eq!(exchange.answered(2, error("cancelled")), ["1 Cancelled "]);
    // With none open, the next is sent alone.
    assert_eq!(exchange.does("show", 0).len(), 1);
}

/// An answer to nothing is nothing, at any time.
#[test]
fn an_answer_to_no_request_is_ignored() {
    let mut session = Session::<Prompter>::new(&PROMPTER);
    for line in [json!({"id": 1, "result": {}}), json!({"result": {}})] {
        let next = session.hear(NOW, line.to_string().as_bytes());
        assert_eq!(next, Ok(Next::Goes));
    }
    let mut exchange = Exchange::started();
    assert_eq!(exchange.answered(1, json!({"result": {}})), [] as [&str; 0]);
    exchange.does("show", 0);
    assert_eq!(exchange.answered(7, json!({"result": {}})), [] as [&str; 0]);
    assert_eq!(
        exchange.hears(&json!({"jsonrpc": "2.0", "result": {}})),
        [] as [Value; 0]
    );
    assert_eq!(
        exchange.answered(1, json!({"result": {}})),
        ["0 Dismissed "]
    );
}
