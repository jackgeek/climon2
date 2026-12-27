//! WIRE-06 (Host): a plugin's `state` notices. Each replaces the last, and
//! the host keeps of one only what it has checked.
use crate::support::{
    harness::{Harness, LOADED},
    name,
    stand_in::StandIn,
};
use climon2_plugin_host::{
    Address, Code, Event, Facts, Fault, HostPort, MOST_ADDRESSES, Report, Role, State,
    TransportAddress, Up, WebAddress,
};
use serde_json::{Value, json};

fn web(origin: &str) -> Address {
    Address::Web(WebAddress::read(origin).unwrap(), Facts::default())
}

fn dial(host: &str, port: u16) -> Address {
    Address::Dial(HostPort::read(&json!({"host": host, "port": port})).unwrap())
}

fn up(addresses: Vec<Address>) -> Report {
    Report::Up(Up {
        addresses,
        unusable: false,
    })
}

fn fault(code: Code, says: Option<&str>) -> Fault {
    Fault {
        code,
        says: says.map(str::to_owned),
    }
}

/// The sentence a surface shows beside the plugin's state.
fn why(harness: &Harness) -> Option<String> {
    harness.report().why(&name("foo"))
}

/// WIRE-06: each of the five states is kept as the plugin's state, and a
/// second notice replaces the first, addresses and error included.
#[test]
fn wire_06_each_notice_replaces_the_last() {
    let mut harness = Harness::loaded(StandIn::exact());
    assert_eq!(harness.report(), &Report::Starting);
    let origin = json!({"origin": "https://foo.example"});
    let failed = fault(Code::ProviderError, Some("no route"));
    for (notice, report) in [
        (json!({"state": "sign-in-needed"}), Report::SignInNeeded),
        (json!({"state": "starting"}), Report::Starting),
        (
            json!({"state": "up", "addresses": [origin]}),
            up(vec![web("https://foo.example")]),
        ),
        (json!({"state": "retrying"}), Report::Retrying(None)),
        (
            json!({"state": "up", "addresses": [origin]}),
            up(vec![web("https://foo.example")]),
        ),
        (
            json!({"state": "failed", "code": "provider-error", "message": "no route"}),
            Report::Failed(failed),
        ),
        (json!({"state": "up"}), up(Vec::new())),
        (json!({"state": "starting"}), Report::Starting),
    ] {
        assert_eq!(harness.states(&notice), [Event::Reported], "{notice}");
        assert_eq!(harness.report(), &report, "{notice}");
        assert!(harness.turn().is_empty());
        assert_eq!(harness.report(), &report, "{notice}");
    }
    assert!(!harness.killed());
    assert_eq!(harness.heard().len(), 2);
}

/// WIRE-06: of several notices in one read only the last is kept.
#[test]
fn wire_06_of_many_notices_the_last_is_kept() {
    let mut harness = Harness::loaded(StandIn::exact());
    for round in 0..500 {
        let state = ["starting", "retrying", "up", "sign-in-needed"][round % 4];
        harness
            .plugin
            .borrow_mut()
            .notify("state", &json!({"state": state}));
    }
    harness
        .plugin
        .borrow_mut()
        .notify("state", &json!({"state": "failed", "code": "internal"}));
    let events = harness.turn();
    assert_eq!(events.len(), 501);
    assert!(events.iter().all(|event| event == &Event::Reported));
    assert_eq!(
        harness.host.state(),
        &State::Loaded(Report::Failed(fault(Code::Internal, None)))
    );
}

/// WIRE-06: an `up` with 5 addresses keeps the first four, in the plugin's
/// order, and the fifth is dropped without a word, whatever it is.
#[test]
fn wire_06_addresses_beyond_the_fourth_are_dropped() {
    assert_eq!(MOST_ADDRESSES, 4);
    let origin = |n: usize| format!("https://n{n}.example");
    let kept: Vec<Address> = (1..=4).map(|n| web(&origin(n))).collect();
    for fifth in [json!({"origin": origin(5)}), json!({"origin": "nonsense"})] {
        let mut given: Vec<Value> = (1..=4).map(|n| json!({"origin": origin(n)})).collect();
        let mut harness = Harness::loaded(StandIn::exact());
        harness.states(&json!({"state": "up", "addresses": given}));
        assert_eq!(harness.report(), &up(kept.clone()));
        given.push(fifth);
        harness.states(&json!({"state": "up", "addresses": given}));
        assert_eq!(harness.report(), &up(kept.clone()));
        assert_eq!(why(&harness), None);
    }
}

/// WIRE-06: `failed` and `retrying` show the code's sentence, with the
/// plugin's own words in quotes after it. A `failed` without a code reads
/// as `internal`; a `retrying` without one shows no sentence.
#[test]
fn wire_06_failed_and_retrying_show_the_codes_sentence() {
    let mut harness = Harness::loaded(StandIn::exact());
    let missing = fault(Code::ProviderMissing, Some("ngrok is not on PATH"));
    let said = "the program it drives is missing or too old; \
                the plugin says \"ngrok is not on PATH\"";
    let notice = json!({"code": "provider-missing", "message": "ngrok is not on PATH"});
    for (state, report) in [
        ("retrying", Report::Retrying(Some(missing.clone()))),
        ("failed", Report::Failed(missing)),
    ] {
        let mut notice = notice.clone();
        notice["state"] = json!(state);
        harness.states(&notice);
        assert_eq!(harness.report(), &report);
        assert_eq!(why(&harness).unwrap(), said);
    }

    harness.states(&json!({"state": "retrying", "code": "provider-error"}));
    assert_eq!(why(&harness).unwrap(), "its provider reported a fault");
    harness.states(&json!({"state": "failed", "code": "bad-options"}));
    assert_eq!(
        why(&harness).unwrap(),
        "its options in transport-foo.toml were not accepted"
    );

    for none in [
        json!({"state": "retrying"}),
        json!({"state": "retrying", "message": "soon"}),
        json!({"state": "retrying", "code": 7, "message": "soon"}),
        json!({"state": "retrying", "code": null}),
    ] {
        harness.states(&none);
        assert_eq!(harness.report(), &Report::Retrying(None), "{none}");
        assert_eq!(why(&harness), None);
    }
    for (internal, says) in [
        (json!({"state": "failed"}), None),
        (json!({"state": "failed", "code": ["x"]}), None),
        (json!({"state": "failed", "code": "later"}), None),
        (
            json!({"state": "failed", "code": "later", "message": "worn out"}),
            Some("worn out"),
        ),
        (json!({"state": "retrying", "code": "later"}), None),
    ] {
        harness.states(&internal);
        let read = fault(Code::Internal, says);
        let expected = match internal["state"].as_str() {
            Some("failed") => Report::Failed(read.clone()),
            _ => Report::Retrying(Some(read.clone())),
        };
        assert_eq!(harness.report(), &expected, "{internal}");
        assert_eq!(why(&harness).unwrap(), read.shown(&name("foo")));
        assert!(why(&harness).unwrap().starts_with("the plugin failed"));
    }
}

/// A state that is neither `failed` nor `retrying` shows no error, whatever
/// code and message its notice holds.
#[test]
fn a_code_on_another_state_is_not_shown() {
    let mut harness = Harness::loaded(StandIn::exact());
    for state in ["starting", "sign-in-needed", "up"] {
        harness.states(&json!({"state": state, "code": "internal", "message": "hm"}));
        assert_eq!(why(&harness), None, "{state}");
    }
}

/// The plugin's words in a notice are made safe to show as an error's
/// are: no control characters, no quotation mark, 500 characters.
#[test]
fn a_notices_message_is_made_safe_to_show() {
    let mut harness = Harness::loaded(StandIn::exact());
    let hostile = format!("a\u{1b}[2J\"b\"\r\n{}", "é".repeat(600));
    harness.states(&json!({"state": "failed", "code": "internal", "message": hostile}));
    let kept = format!("a[2J'b'{}", "é".repeat(493));
    assert_eq!(kept.chars().count(), 500);
    assert_eq!(
        why(&harness).unwrap(),
        format!("the plugin failed; the plugin says \"{kept}\"")
    );
}

/// WIRE-06: at the hub end addresses in `state` are never used: an `up`
/// there holds none, and none is counted as unusable.
#[test]
fn wire_06_at_the_hub_end_addresses_are_never_used() {
    let mut harness = Harness::loaded_for(StandIn::exact(), Role::Hub);
    let addresses = json!([
        {"host": "relay.example", "port": 7420},
        {"transport": "abc"},
        {"origin": "https://foo.example"},
        "nonsense",
    ]);
    harness.states(&json!({"state": "up", "addresses": addresses}));
    assert_eq!(harness.report(), &up(Vec::new()));
    assert_eq!(why(&harness), None);
    harness.states(&json!({"state": "sign-in-needed"}));
    assert_eq!(harness.report(), &Report::SignInNeeded);
}

/// Each role's `up` holds addresses of its own shape, in the plugin's
/// order.
#[test]
fn an_up_notice_holds_addresses_of_its_roles_shape() {
    let mut harness = Harness::loaded_for(StandIn::exact(), Role::Relay);
    let addresses = json!([
        {"transport": "tunnel-7f3a.euw"},
        {"host": "relay.example", "port": 7420},
        {"host": "::1", "port": 1},
    ]);
    harness.states(&json!({"state": "up", "addresses": addresses}));
    let transport = TransportAddress::read("tunnel-7f3a.euw").unwrap();
    assert_eq!(transport.as_str(), "tunnel-7f3a.euw");
    assert_eq!(
        harness.report(),
        &up(vec![
            Address::Transport(transport),
            dial("relay.example", 7420),
            dial("::1", 1),
        ])
    );
}

/// A notice the host cannot read is ignored, as a notification it does not
/// know is: what the plugin said last stays, and the plugin is not
/// stopped.
#[test]
fn a_notice_without_a_state_the_host_knows_is_ignored() {
    let mut harness = Harness::loaded(StandIn::exact());
    harness.states(&json!({"state": "up", "addresses": [{"origin": "https://foo.example"}]}));
    let last = harness.report().clone();
    for unread in [
        json!({}),
        json!({"state": "later"}),
        json!({"state": "Up"}),
        json!({"state": 4}),
        json!({"state": null}),
        json!({"State": "failed"}),
        json!(["up"]),
        json!("up"),
        Value::Null,
    ] {
        assert!(harness.states(&unread).is_empty(), "{unread}");
        assert_eq!(harness.report(), &last, "{unread}");
    }
    assert!(
        harness
            .says(b"{\"jsonrpc\":\"2.0\",\"method\":\"state\"}\n")
            .is_empty()
    );
    assert!(
        harness
            .says(b"{\"jsonrpc\":\"2.0\",\"method\":\"State\",\"params\":{\"state\":\"failed\"}}\n")
            .is_empty()
    );
    assert_eq!(harness.report(), &last);
    assert!(!harness.killed());
}

/// What a plugin said goes when it does: a plugin that exits leaves no
/// addresses behind.
#[test]
fn a_plugin_that_goes_away_leaves_no_report() {
    let mut harness = Harness::loaded(StandIn::exact());
    harness.states(&json!({"state": "up", "addresses": [{"origin": "https://foo.example"}]}));
    harness.plugin.borrow_mut().exit();
    harness.turn();
    assert_eq!(harness.host.state(), &State::Exited);
    assert_ne!(harness.host.state(), &LOADED);
}
