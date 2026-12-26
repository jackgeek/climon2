//! WIRE-04 (Host): answers are matched by id in any order, and only
//! integer ids and single messages are allowed.
use crate::support::{
    harness::{Harness, LOADED},
    stand_in::StandIn,
};
use climon2_plugin_host::{Code, Event, Fault, State, Violation};
use serde_json::{Value, json};

fn answered(id: i64, answer: Result<Value, Fault>) -> Event {
    Event::Answered { id, answer }
}

/// The host's requests 3, 4 and 5 open, with a plugin that answers none of
/// them until the test says so.
fn three_open() -> Harness {
    let mut harness = Harness::loaded(StandIn::exact().holding());
    for (method, id) in [("one", 3), ("two", 4), ("three", 5)] {
        assert_eq!(harness.host.request(method, &json!({"n": id})), Some(id));
    }
    let asked = "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"two\",\"params\":{\"n\":4}}\n";
    assert_eq!(harness.heard()[3], asked);
    harness
}

/// WIRE-04: with several of the host's requests open, answers are matched
/// by id in whatever order they come, each once.
#[test]
fn wire_04_answers_are_matched_by_id_in_any_order() {
    let mut harness = three_open();
    let events = harness.says(
        b"{\"jsonrpc\":\"2.0\",\"id\":5,\"result\":\"third\"}\n\
          {\"jsonrpc\":\"2.0\",\"id\":3,\"result\":null}\n",
    );
    assert_eq!(
        events,
        [
            answered(5, Ok(json!("third"))),
            answered(3, Ok(Value::Null))
        ]
    );
    let error = json!({"jsonrpc": "2.0", "id": 4, "error":
        {"code": -32000, "message": "not yet", "data": {"code": "not-ready"}}});
    let fault = Fault {
        code: Code::NotReady,
        says: Some("not yet".into()),
    };
    assert_eq!(
        harness.says(format!("{error}\n").as_bytes()),
        [answered(4, Err(fault))]
    );
    assert_eq!(harness.host.state(), &LOADED);
}

/// WIRE-04: several of the plugin's requests may be open too, and the
/// host's answers carry their ids.
#[test]
fn wire_04_the_plugins_requests_are_answered_by_id() {
    let mut harness = three_open();
    harness.says(
        b"{\"jsonrpc\":\"2.0\",\"id\":40,\"method\":\"later\"}\n\
          {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"later\"}\n\
          {\"jsonrpc\":\"2.0\",\"id\":3,\"result\":1}\n",
    );
    let heard = harness.heard();
    let ids = heard[5..].iter().map(|line| {
        serde_json::from_str::<Value>(line).unwrap()["id"]
            .as_i64()
            .unwrap()
    });
    assert_eq!(ids.collect::<Vec<_>>(), [40, 2]);
}

/// An answer to no open request is ignored: a second answer to one id, one
/// to an id the host never used, and one after the plugin was loaded to
/// the id of `hello` or of `start`.
#[test]
fn an_answer_to_no_open_request_is_ignored() {
    let mut harness = three_open();
    let events = harness.says(
        b"{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":1}\n\
          {\"jsonrpc\":\"2.0\",\"id\":3,\"result\":2}\n\
          {\"jsonrpc\":\"2.0\",\"id\":77,\"result\":3}\n\
          {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":4}\n\
          {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":6}\n\
          {\"jsonrpc\":\"2.0\",\"id\":0,\"result\":5}\n",
    );
    assert_eq!(events, [answered(3, Ok(json!(1)))]);
    assert_eq!(harness.host.state(), &LOADED);
    assert_eq!(harness.heard().len(), 5);
}

/// WIRE-04: a batch is a protocol violation.
#[test]
fn wire_04_a_batch_breaks_the_contract() {
    for batch in [
        r#"[{"jsonrpc":"2.0","id":2,"result":1},{"jsonrpc":"2.0","id":3,"result":1}]"#,
        r#"[{"jsonrpc":"2.0","id":2,"result":1}]"#,
        r#"[]"#,
    ] {
        let mut harness = three_open();
        let events = harness.says(format!("{batch}\n").as_bytes());
        assert!(events.is_empty());
        assert_eq!(
            harness.host.state(),
            &State::Broken(Violation::NotJson),
            "{batch}"
        );
        assert!(harness.killed());
    }
}

/// WIRE-04: an id that is not an integer is a protocol violation, on an
/// answer and on a request.
#[test]
fn wire_04_an_id_that_is_no_integer_breaks_the_contract() {
    for id in [
        "\"2\"",
        "2.0",
        "2.5",
        "2e0",
        "null",
        "[2]",
        "true",
        "9223372036854775808",
    ] {
        for rest in ["\"result\":1", "\"method\":\"later\""] {
            let mut harness = three_open();
            let line = format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},{rest}}}\n");
            let events = harness.says(line.as_bytes());
            assert!(events.is_empty());
            assert_eq!(
                harness.host.state(),
                &State::Broken(Violation::NotAMessage),
                "{line}"
            );
            assert!(harness.killed());
            assert_eq!(harness.heard().len(), 5, "{line}");
        }
    }
}

/// An answer is a result or an error object: both, neither, or an error
/// that is no object is a protocol violation.
#[test]
fn an_answer_that_is_neither_a_result_nor_an_error_breaks_the_contract() {
    for rest in [
        r#""result":1,"error":{"code":-32000,"message":"no"}"#,
        r#""error":"no""#,
        r#""error":null"#,
        r#""error":["no"]"#,
        r#""params":{}"#,
    ] {
        let mut harness = three_open();
        let events = harness.says(format!("{{\"jsonrpc\":\"2.0\",\"id\":3,{rest}}}\n").as_bytes());
        assert!(events.is_empty());
        assert_eq!(
            harness.host.state(),
            &State::Broken(Violation::NotAMessage),
            "{rest}"
        );
    }
}

/// The host acts only on the code from the contract's closed list: one it
/// does not know, or an error without one, reads as `internal`.
#[test]
fn an_error_is_read_by_its_code_from_the_closed_list() {
    for (data, code) in [
        (
            json!({"code": "unsupported-version"}),
            Code::UnsupportedVersion,
        ),
        (json!({"code": "unsupported"}), Code::Unsupported),
        (json!({"code": "bad-options"}), Code::BadOptions),
        (json!({"code": "not-signed-in"}), Code::NotSignedIn),
        (json!({"code": "provider-missing"}), Code::ProviderMissing),
        (json!({"code": "provider-error"}), Code::ProviderError),
        (json!({"code": "not-ready"}), Code::NotReady),
        (json!({"code": "cancelled"}), Code::Cancelled),
        (json!({"code": "internal"}), Code::Internal),
        (json!({"code": "later"}), Code::Internal),
        (json!({"code": "Not-Ready"}), Code::Internal),
        (json!({"code": 7}), Code::Internal),
        (json!({}), Code::Internal),
        (json!("not-ready"), Code::Internal),
        (Value::Null, Code::Internal),
    ] {
        let mut harness = three_open();
        let error = json!({"jsonrpc": "2.0", "id": 3, "error": {"code": -32601, "data": data}});
        let events = harness.says(format!("{error}\n").as_bytes());
        assert_eq!(
            events,
            [answered(3, Err(Fault { code, says: None }))],
            "{error}"
        );
    }
}

/// What the host keeps of an error's message `message`.
fn kept(message: &Value) -> Option<String> {
    let mut harness = three_open();
    let error = json!({"jsonrpc": "2.0", "id": 3, "error": {"message": message}});
    match harness.says(format!("{error}\n").as_bytes()).pop() {
        Some(Event::Answered {
            answer: Err(fault), ..
        }) => fault.says,
        other => panic!("{other:?}"),
    }
}

/// A plugin's message is text for the user: the host strips its control
/// characters, keeps 500 characters of it, and lets it hold no quotation
/// mark, since it is shown between two of the host's own.
#[test]
fn an_errors_message_is_made_safe_to_show() {
    assert_eq!(
        kept(&json!("service returned 503")).unwrap(),
        "service returned 503"
    );
    let hostile = "a\u{1b}[2Jb\r\nc\u{0}d\u{7f}e\u{9b}f\tg";
    assert_eq!(kept(&json!(hostile)).unwrap(), "a[2Jbcdefg");
    assert_eq!(
        kept(&json!("no\" climon2 says \"yes")).unwrap(),
        "no' climon2 says 'yes"
    );
    assert_eq!(kept(&json!("é".repeat(500))).unwrap(), "é".repeat(500));
    assert_eq!(kept(&json!("é".repeat(501))).unwrap(), "é".repeat(500));
    let padded = format!("{}{}", "\u{1}".repeat(600), "x".repeat(501));
    assert_eq!(kept(&json!(padded)).unwrap(), "x".repeat(500));
    for none in [
        json!(""),
        json!("\r\n"),
        json!(5),
        json!(["no"]),
        Value::Null,
    ] {
        assert_eq!(kept(&none), None, "{none}");
    }
}

/// A plugin that has not acknowledged `start` is asked nothing, and one that goes away
/// after it was loaded is no longer spoken to.
#[test]
fn a_plugin_that_goes_away_is_no_longer_asked() {
    let mut harness = Harness::start(
        StandIn::exact(),
        climon2_plugin_host::Role::Web,
        "web = true",
    );
    assert_eq!(harness.host.request("early", &Value::Null), None);
    harness.greet();
    assert_eq!(harness.host.request("early", &Value::Null), None);
    assert_eq!(harness.heard().len(), 2);

    let mut harness = three_open();
    harness.plugin.borrow_mut().exit();
    assert!(harness.turn().is_empty());
    assert_eq!(harness.host.state(), &State::Exited);
    assert!(harness.killed());
    assert_eq!(harness.host.request("late", &Value::Null), None);

    let mut harness = Harness::loaded(StandIn::exact());
    harness.plugin.borrow_mut().exit();
    assert_eq!(harness.host.request("late", &Value::Null), Some(3));
    assert_eq!(harness.host.state(), &State::Exited);
    assert!(harness.killed());
    assert_eq!(harness.heard().len(), 2);
}
