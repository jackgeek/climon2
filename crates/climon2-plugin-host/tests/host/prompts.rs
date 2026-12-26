//! PRM-01 and PRM-06 (Host): a plugin's prompts. `show` and `ask` each
//! open the one prompt a plugin may have, which waits with no deadline
//! until its user replies or the plugin withdraws it. A reply's line goes
//! to the plugin that asked and nowhere else.
use crate::support::{
    harness::{Harness, LOADED},
    stand_in::StandIn,
};
use climon2_plugin_host::{
    Answer, Event, LONGEST_ANSWER, Prompt, PromptKind, PromptNumber, Reply, Role, State,
    Unresolved, Violation,
};
use serde_json::{Value, json};
use std::time::Duration;

/// A loaded plugin sends the prompt `method` as its request `id`, and the
/// host takes a turn.
pub fn prompts(harness: &mut Harness, id: i64, method: &str, params: &Value) -> Vec<Event> {
    harness.plugin.borrow_mut().request(id, method, params);
    harness.turn()
}

/// A loaded plugin whose request 7 is an open prompt, and the prompt.
pub fn open(method: &str, params: &Value) -> (Harness, Prompt) {
    let mut harness = Harness::loaded(StandIn::exact());
    let events = prompts(&mut harness, 7, method, params);
    let prompt = harness.host.prompt().expect("a prompt waits").clone();
    assert_eq!(events, [Event::Prompted(prompt.number())]);
    (harness, prompt)
}

fn asked(hidden: bool) -> (Harness, Prompt) {
    open("ask", &json!({"text": "Passphrase?", "hidden": hidden}))
}

/// Every line the host wrote after `hello` and `start`: its answers to the
/// plugin's own requests.
pub fn answers(harness: &Harness) -> Vec<String> {
    harness.heard()[2..].to_vec()
}

/// The line that answers the request `id` with an error.
pub fn error(id: i64, number: i64, message: &str, code: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"error\":{{\"code\":{number},\
         \"message\":\"{message}\",\"data\":{{\"code\":\"{code}\"}}}}}}\n"
    )
}

fn cancelled(id: i64) -> String {
    error(id, -32000, "the user backed out", "cancelled")
}

fn line(typed: &str) -> Reply {
    Reply::Line(Answer::line(typed).unwrap())
}

/// PRM-01: a `show` waits with its text, its `https` address and its code,
/// under the plugin's name. Dismissed, it returns an empty result under
/// the plugin's own id, and no prompt waits any more.
#[test]
fn prm_01_a_show_waits_until_it_is_dismissed() {
    let sent = json!({
        "text": "Sign in to Foo",
        "url": "https://login.foo.example/a/1b2c?x=1#top",
        "code": "ABCD-1234",
        "later": true,
    });
    let (mut harness, prompt) = open("show", &sent);
    assert_eq!(prompt.plugin().as_str(), "foo");
    assert_eq!(
        prompt.heading(),
        "From the transport plugin foo, not from climon2:"
    );
    assert_eq!(prompt.text(), "Sign in to Foo");
    let kind = PromptKind::Show {
        url: Some("https://login.foo.example/a/1b2c?x=1#top".to_owned()),
        code: Some("ABCD-1234".to_owned()),
    };
    assert_eq!(prompt.kind(), &kind);
    assert_eq!(answers(&harness), [""; 0], "it returns only when dismissed");

    assert!(harness.host.answer(prompt.number(), Reply::Dismissed));
    assert_eq!(
        answers(&harness),
        ["{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{}}\n"]
    );
    assert_eq!(harness.host.prompt(), None);
    assert_eq!(harness.turn(), []);
    assert_eq!(harness.host.state(), &LOADED);
}

/// PRM-01: a `show` needs neither an address nor a code, and a null stands
/// for one left out.
#[test]
fn prm_01_a_show_may_carry_text_alone() {
    for sent in [
        json!({"text": "Enable HTTPS certificates"}),
        json!({"text": "Enable HTTPS certificates", "url": null, "code": null}),
    ] {
        let (_, prompt) = open("show", &sent);
        let kind = PromptKind::Show {
            url: None,
            code: None,
        };
        assert_eq!(prompt.kind(), &kind);
    }
}

/// PRM-01: an `ask`, plain or hidden, returns the one line its user gave,
/// exactly, whatever it holds.
#[test]
fn prm_01_an_ask_returns_one_line() {
    for hidden in [false, true] {
        let (mut harness, prompt) = asked(hidden);
        assert_eq!(prompt.text(), "Passphrase?");
        assert_eq!(prompt.kind(), &PromptKind::Ask { hidden });
        assert!(harness.host.answer(prompt.number(), line("s3 \"cr\\et\tλ")));
        assert_eq!(
            answers(&harness),
            ["{\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"answer\":\"s3 \\\"cr\\\\et\\tλ\"}}\n"]
        );
        assert_eq!(harness.host.prompt(), None);
    }
}

/// PRM-01: an answer is one line. What follows the first line ending is
/// not part of it, an empty line is an answer, and there is none in more
/// than the longest the host hands on.
#[test]
fn prm_01_an_answer_is_the_first_line_typed() {
    for (typed, answer) in [
        ("yes\nrm -rf", "yes"),
        ("yes\r\n", "yes"),
        ("a\rb", "a"),
        ("", ""),
        ("\n", ""),
    ] {
        let (mut harness, prompt) = asked(false);
        assert!(harness.host.answer(prompt.number(), line(typed)));
        let sent: Value = serde_json::from_str(&answers(&harness)[0]).unwrap();
        assert_eq!(sent["result"]["answer"], answer, "{typed:?}");
    }
    let longest = "λ".repeat(LONGEST_ANSWER);
    assert!(Answer::line(&longest).is_some());
    assert!(Answer::line(&format!("{longest}\nmore")).is_some());
    assert!(Answer::line(&format!("{longest}λ")).is_none());
}

/// PRM-01: backing out of either kind answers `cancelled`.
#[test]
fn prm_01_backing_out_answers_cancelled() {
    for (method, sent) in [
        ("show", json!({"text": "Sign in"})),
        ("ask", json!({"text": "Token?", "hidden": true})),
    ] {
        let (mut harness, prompt) = open(method, &sent);
        assert!(harness.host.answer(prompt.number(), Reply::Cancelled));
        assert_eq!(answers(&harness), [cancelled(7)], "{method}");
        assert_eq!(harness.host.prompt(), None);
    }
}

/// PRM-01: a second prompt while one is open gets an error at once. The
/// first is untouched, and is answered as if nothing had happened.
#[test]
fn prm_01_a_second_prompt_gets_an_error() {
    let (mut harness, first) = asked(true);
    for (id, method, sent) in [
        (8, "show", json!({"text": "Another"})),
        (9, "ask", json!({"text": "Another?", "hidden": false})),
        (7, "ask", json!({"text": "Another?", "hidden": false})),
    ] {
        assert_eq!(prompts(&mut harness, id, method, &sent), []);
        let second = error(id, -32000, "a prompt of this plugin is open", "not-ready");
        assert_eq!(answers(&harness).last(), Some(&second));
        assert_eq!(harness.host.prompt(), Some(&first));
    }
    assert!(harness.host.answer(first.number(), line("first")));
    assert!(answers(&harness)[3].contains("\"id\":7,\"result\":{\"answer\":\"first\"}"));

    let events = prompts(&mut harness, 10, "show", &json!({"text": "Next"}));
    let next = harness.host.prompt().unwrap();
    assert_eq!(events, [Event::Prompted(next.number())]);
    assert_ne!(next.number(), first.number());
}

/// PRM-01: `prompt-done` removes the open prompt. Its request is answered
/// `cancelled`, so each request has had one answer, and a reply that comes
/// after it reaches nobody.
#[test]
fn prm_01_prompt_done_withdraws_the_open_prompt() {
    let (mut harness, prompt) = asked(true);
    let events = harness.says(b"{\"jsonrpc\":\"2.0\",\"method\":\"prompt-done\"}\n");
    assert_eq!(events, [Event::Unprompted(prompt.number())]);
    assert_eq!(harness.host.prompt(), None);
    let withdrawn = error(7, -32000, "the plugin withdrew the prompt", "cancelled");
    assert_eq!(answers(&harness), std::slice::from_ref(&withdrawn));

    assert!(!harness.host.answer(prompt.number(), line("too late")));
    assert!(!harness.host.answer(prompt.number(), Reply::Cancelled));
    assert_eq!(answers(&harness), [withdrawn]);
    assert_eq!(harness.host.state(), &LOADED);
}

/// PRM-01: with no prompt open, `prompt-done` does nothing, in any role.
#[test]
fn prm_01_prompt_done_with_nothing_open_is_ignored() {
    for role in [Role::Web, Role::Hub, Role::Relay] {
        let mut harness = Harness::loaded_for(StandIn::exact(), role);
        harness
            .plugin
            .borrow_mut()
            .notify("prompt-done", &json!({}));
        assert_eq!(harness.turn(), []);
        assert_eq!(answers(&harness), [""; 0]);
        assert_eq!(harness.host.state(), &LOADED);
    }
}

/// PRM-01: the host sets no deadline on a prompt. Left open for hours on
/// the test's clock, past every bound the host keeps elsewhere, it still
/// waits and is answered as on the first day.
#[test]
fn prm_01_a_prompt_never_times_out() {
    let (mut harness, prompt) = asked(true);
    let waits = [
        Duration::from_millis(9_999),
        Duration::from_millis(1),
        Duration::from_secs(30),
        Duration::from_secs(60),
        Duration::from_secs(5 * 60 * 60),
        Duration::from_secs(72 * 60 * 60),
    ];
    for wait in waits {
        assert_eq!(harness.pass(wait), [], "{wait:?}");
        assert_eq!(harness.host.prompt(), Some(&prompt));
        assert_eq!(answers(&harness), [""; 0]);
    }
    assert_eq!(harness.host.state(), &LOADED);
    assert!(
        harness
            .host
            .answer(prompt.number(), line("after three days"))
    );
    assert_eq!(answers(&harness).len(), 1);
}

/// A reply the prompt's kind does not take is handed to nobody: a `show`
/// is given no line and an `ask` is not dismissed. The prompt stays open.
#[test]
fn a_reply_of_the_other_kind_is_not_handed_on() {
    let (mut harness, show) = open("show", &json!({"text": "Sign in"}));
    assert!(
        !harness
            .host
            .answer(show.number(), line("typed into a show"))
    );
    assert_eq!(harness.host.prompt(), Some(&show));
    assert_eq!(answers(&harness), [""; 0]);

    let (mut harness, ask) = asked(false);
    assert!(!harness.host.answer(ask.number(), Reply::Dismissed));
    assert_eq!(harness.host.prompt(), Some(&ask));
    assert_eq!(answers(&harness), [""; 0]);
}

/// PRM-06: with two plugins running, each with an `ask` open, an answer
/// reaches only the plugin that asked. The other host refuses a reply
/// that names the first one's prompt, and its own prompt still waits.
#[test]
fn prm_06_an_answer_reaches_only_the_plugin_that_asked() {
    for hidden in [true, false] {
        let (mut asking, prompt) = asked(hidden);
        let (mut other, others) = asked(hidden);
        assert_ne!(prompt.number(), others.number());

        assert!(!other.host.answer(prompt.number(), line("xyzzy-7c1")));
        assert!(asking.host.answer(prompt.number(), line("xyzzy-7c1")));

        assert!(answers(&asking)[0].contains("\"answer\":\"xyzzy-7c1\""));
        assert_eq!(answers(&other), [""; 0]);
        assert_eq!(other.host.prompt(), Some(&others));
        assert_eq!(asking.turn(), []);
        assert_eq!(other.turn(), []);
    }
}

/// PRM-06: an answer is in no log and no file. The host has nothing to
/// write with but its plugin's pipe, so this checks what could carry one
/// elsewhere: the debug print of every type that holds an answer, and of
/// the host's state and events once it has handed one on.
#[test]
fn prm_06_an_answer_is_in_no_debug_print() {
    let answer = Answer::line("xyzzy-7c1").unwrap();
    assert_eq!(format!("{answer:?}"), "Answer(not shown)");
    let reply = Reply::Line(answer);
    assert_eq!(format!("{reply:?} {reply:#?}").matches("xyzzy").count(), 0);
    assert!(format!("{reply:?}").starts_with("Line("));

    let (mut harness, prompt) = asked(true);
    assert!(harness.host.answer(prompt.number(), reply));
    let events = harness.turn();
    let printed = format!("{events:?} {:?} {prompt:?}", harness.host.state());
    assert!(!printed.contains("xyzzy"), "{printed}");
}

/// PRM-06: every prompt is labelled with its plugin's name, and a prompt's
/// words, address and code are in no debug print either: they belong on
/// the surface its user opens and nowhere else.
#[test]
fn prm_06_a_prompt_is_labelled_and_its_words_are_not_printed() {
    let sent = json!({
        "text": "Sign in at the address",
        "url": "https://login.foo.example/device",
        "code": "WXYZ-9876",
    });
    let (_, show) = open("show", &sent);
    let (_, ask) = asked(true);
    let number = |prompt: &Prompt| format!("{:?}", prompt.number());
    let printed = format!("{show:?}");
    assert!(printed.starts_with("Prompt("), "{printed}");
    assert!(printed.ends_with(", foo, show)"), "{printed}");
    assert!(number(&show).contains(printed[7..].split(',').next().unwrap()));
    assert!(format!("{ask:?}").ends_with(", foo, ask)"));
    for prompt in [show, ask] {
        assert!(prompt.heading().contains("plugin foo,"));
        let printed = format!("{prompt:?} {:?} {:#?}", prompt.kind(), prompt.kind());
        for word in ["Sign", "address", "login", "WXYZ", "Passphrase"] {
            assert!(!printed.contains(word), "{printed}");
        }
    }
}

/// Each way a loaded plugin goes away with a prompt open.
fn goes(harness: &mut Harness, how: &str) -> Vec<Event> {
    match how {
        "exits" => harness.plugin.borrow_mut().exit(),
        "breaks the contract" => harness.plugin.borrow_mut().say(b"\r\n"),
        _ => {
            harness.plugin.borrow_mut().exit();
            assert!(harness.asks(7));
            return Vec::new();
        }
    }
    harness.turn()
}

/// A plugin that exits or breaks the contract takes its open prompt with
/// it, on whichever turn or request the host learns of it: the surface is
/// told, the prompt is gone, and no reply is written to it afterwards.
#[test]
fn a_plugin_that_goes_takes_its_prompt_with_it() {
    for (how, state) in [
        ("exits", State::Exited),
        ("breaks the contract", State::Broken(Violation::ControlByte)),
        ("is found gone by a request", State::Exited),
    ] {
        let mut harness = Harness::loaded_for(StandIn::exact(), Role::Hub);
        let params = json!({"text": "Passphrase?", "hidden": true});
        prompts(&mut harness, 7, "ask", &params);
        let prompt = harness.host.prompt().expect("a prompt waits").clone();
        let mut events = goes(&mut harness, how);
        assert_eq!(harness.host.state(), &state, "{how}");
        assert_eq!(harness.host.prompt(), None, "{how}");
        assert!(!harness.host.answer(prompt.number(), line("to nobody")));
        assert!(!harness.host.answer(prompt.number(), Reply::Cancelled));
        harness.host.cannot_prompt();
        events.extend(harness.turn());
        // The request that found the plugin gone is over too.
        let unasked = Event::Resolved {
            relay: 7,
            answer: Err(Unresolved::Gone),
        };
        events.retain(|event| *event != unasked);
        assert_eq!(events, [Event::Unprompted(prompt.number())], "{how}");
        assert_eq!(harness.turn(), [], "{how}");
        let written = harness.heard().len();
        assert_eq!(written, if how == "exits" { 2 } else { written.min(3) });
        assert!(!harness.heard().concat().contains("to nobody"));
    }
}

/// PRM-01: where the host cannot prompt, every prompt is answered
/// `unsupported` at once and none waits, one that was already open
/// included.
#[test]
fn prm_01_a_host_that_cannot_prompt_answers_unsupported() {
    let unsupported = |id| {
        let message = "this climon2 has nowhere to show a prompt";
        error(id, -32000, message, "unsupported")
    };
    let mut harness = Harness::loaded(StandIn::exact());
    harness.host.cannot_prompt();
    assert_eq!(answers(&harness), [""; 0]);
    let show = prompts(&mut harness, 4, "show", &json!({"text": "Sign in"}));
    let ask = prompts(&mut harness, 5, "ask", &json!({"text": 7}));
    assert_eq!((show, ask), (vec![], vec![]));
    assert_eq!(harness.host.prompt(), None);
    assert_eq!(answers(&harness), [unsupported(4), unsupported(5)]);

    let (mut harness, prompt) = asked(true);
    harness.host.cannot_prompt();
    assert_eq!(harness.host.prompt(), None);
    assert_eq!(answers(&harness), [unsupported(7)]);
    assert!(!harness.host.answer(prompt.number(), Reply::Cancelled));
    assert_eq!(harness.turn(), []);
    assert_eq!(answers(&harness).len(), 1);
}

/// Told before its plugin is loaded that it cannot prompt, a host writes
/// nothing then and answers `unsupported` once prompts come.
#[test]
fn a_host_may_be_told_it_cannot_prompt_before_the_plugin_is_loaded() {
    let mut harness = Harness::start(StandIn::exact(), Role::Relay, "link = [\"relay\"]");
    harness.host.cannot_prompt();
    harness.greet();
    harness.turn();
    assert_eq!(harness.host.state(), &LOADED);
    assert_eq!(answers(&harness), [""; 0]);
    prompts(
        &mut harness,
        1,
        "ask",
        &json!({"text": "?", "hidden": true}),
    );
    assert!(answers(&harness)[0].contains("\"data\":{\"code\":\"unsupported\"}"));
}

/// No number names a prompt that never was.
#[test]
fn a_reply_to_no_prompt_is_handed_to_nobody() {
    let (mut harness, prompt) = asked(false);
    let numbers: Vec<PromptNumber> = (0..3).map(|_| asked(false).1.number()).collect();
    for number in numbers {
        assert!(!harness.host.answer(number, line("stray")));
    }
    assert_eq!(answers(&harness), [""; 0]);
    assert_eq!(harness.host.prompt(), Some(&prompt));
}
