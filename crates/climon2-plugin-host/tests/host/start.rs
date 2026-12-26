//! WIRE-05 and WIRE-08 (Host): `start`, its acknowledgement within 10
//! seconds, and what a plugin may not send before it.
use crate::support::{
    Installed,
    harness::{EVERYTHING, Harness, LOADED},
    name,
    stand_in::{StandIn, Start},
};
use climon2_plugin_host::{
    AtStart, Code, NotLoaded, Options, Report, Role, START_WITHIN, Serving, State, Violation,
};
use serde_json::{Value, json};
use std::time::Duration;

const MILLISECOND: Duration = Duration::from_millis(1);
const DAY: Duration = Duration::from_secs(86_400);

fn options(file: &str) -> Options {
    let installed = Installed::new();
    installed.write_options(file);
    installed.snapshot().of(&name("foo")).unwrap()
}

/// WIRE-05: `start` carries the port for the web role and the relay end,
/// and only the options at the hub end. It follows the reply to `hello`
/// at once. The bytes are written here by hand.
#[test]
fn wire_05_start_carries_the_port_and_the_options() {
    for (serving, port) in [
        (Serving::Web { port: 8080 }, "\"port\":8080,"),
        (Serving::Relay { port: 65_535 }, "\"port\":65535,"),
        (Serving::Relay { port: 1 }, "\"port\":1,"),
        (Serving::Hub, ""),
    ] {
        let options = options("public = false\n");
        let mut harness = Harness::serving(StandIn::exact(), serving, EVERYTHING, options);
        assert_eq!(harness.heard().len(), 1);
        harness.greet();
        let start = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"start\",\
             \"params\":{{{port}\"options\":{{\"public\":false}}}}}}\n"
        );
        assert_eq!(harness.heard()[1], start);
        assert!(harness.turn().is_empty());
        assert_eq!(harness.host.state(), &LOADED);
        assert_eq!(harness.heard().len(), 2);
    }
}

/// WIRE-05: nothing else of the host goes in `start`: at the hub end its
/// parameters are the options and no other field.
#[test]
fn wire_05_start_carries_nothing_else() {
    for (serving, fields) in [
        (Serving::Web { port: 8080 }, vec!["options", "port"]),
        (Serving::Relay { port: 7420 }, vec!["options", "port"]),
        (Serving::Hub, vec!["options"]),
    ] {
        let mut harness = Harness::serving(StandIn::exact(), serving, EVERYTHING, options(""));
        harness.greet();
        let start: Value = serde_json::from_str(&harness.heard()[1]).unwrap();
        let params = start["params"].as_object().unwrap();
        assert_eq!(params.keys().collect::<Vec<_>>(), fields);
        assert_eq!(params["options"], json!({}));
    }
}

/// WIRE-05: an acknowledgement missing at 10 seconds on the test's clock
/// stops the plugin, and not a millisecond before. The 10 seconds run from
/// `start`, whenever the reply to `hello` came.
#[test]
fn wire_05_a_missing_acknowledgement_stops_the_plugin_at_ten_seconds() {
    assert_eq!(START_WITHIN, Duration::from_secs(10));
    for hello_took in [Duration::ZERO, Duration::from_secs(7)] {
        let plugin = StandIn::exact().start(Start::Silent);
        let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
        harness.pass(hello_took);
        assert_eq!(harness.host.state(), &State::Unacknowledged);
        harness.pass(START_WITHIN - MILLISECOND);
        assert_eq!(harness.host.state(), &State::Unacknowledged);
        assert!(!harness.killed());
        harness.pass(MILLISECOND);
        assert_eq!(harness.not_loaded(), "it did not answer within 10 seconds");
        assert_eq!(
            harness.host.state(),
            &State::NotLoaded(AtStart::NoAnswer.into())
        );
        assert!(harness.killed());
        harness.pass(DAY);
        assert_eq!(harness.heard().len(), 3);
        assert!(harness.heard()[2].contains("\"stop\""));
    }
}

/// WIRE-05: an acknowledgement one millisecond short of the bound is
/// accepted, and so is one the host reads in the turn the bound falls in.
/// After it the host sets no deadline: the transport comes up a day later,
/// and the host shows the state meanwhile.
#[test]
fn wire_05_a_late_acknowledgement_within_the_bound_is_accepted() {
    for late in [START_WITHIN - MILLISECOND, START_WITHIN] {
        let plugin = StandIn::exact().start(Start::Silent);
        let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
        harness.greet();
        harness.pass(START_WITHIN - MILLISECOND);
        harness.plugin.borrow_mut().acknowledge();
        harness.pass(late - (START_WITHIN - MILLISECOND));
        assert_eq!(harness.host.state(), &LOADED);
        harness.pass(DAY);
        assert_eq!(harness.host.state(), &LOADED);
        assert!(!harness.killed());
        let events = harness.states(&json!({"state": "up", "addresses": []}));
        assert_eq!(events.len(), 1);
        assert!(matches!(harness.report(), Report::Up(_)));
        harness.pass(DAY);
        assert!(matches!(harness.report(), Report::Up(_)));
    }
}

/// Any result acknowledges `start`: the host reads nothing in it.
#[test]
fn any_result_acknowledges_start() {
    for result in [json!(null), json!({"later": true}), json!([1]), json!("ok")] {
        let plugin = StandIn::exact().start(Start::Silent);
        let mut harness = Harness::start(plugin, Role::Hub, EVERYTHING);
        harness.greet();
        let ack = json!({"jsonrpc": "2.0", "id": 2, "result": result});
        assert!(harness.says(format!("{ack}\n").as_bytes()).is_empty());
        assert_eq!(harness.host.state(), &LOADED, "{result}");
    }
}

/// A plugin that answers `start` with an error is stopped and not loaded,
/// with the host's sentence for the code and the plugin's own words in
/// quotes. `bad-options` names the options file.
#[test]
fn a_plugin_that_refuses_start_is_not_loaded() {
    for (code, message, read, sentence) in [
        (
            "bad-options",
            "unknown option \"allow_emials\"",
            Code::BadOptions,
            "its options in transport-foo.toml were not accepted; \
             the plugin says \"unknown option 'allow_emials'\"",
        ),
        (
            "bad-options",
            "",
            Code::BadOptions,
            "its options in transport-foo.toml were not accepted",
        ),
        (
            "provider-missing",
            "ngrok 3.2 or later is needed",
            Code::ProviderMissing,
            "the program it drives is missing or too old; \
             the plugin says \"ngrok 3.2 or later is needed\"",
        ),
        ("later", "", Code::Internal, "the plugin failed"),
    ] {
        let plugin = StandIn::exact().start(Start::Error(code, message));
        let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
        harness.greet();
        assert!(harness.turn().is_empty());
        assert_eq!(harness.not_loaded(), sentence);
        let State::NotLoaded(refusal) = harness.host.state() else {
            panic!("{code}");
        };
        let name = name("foo");
        let why = NotLoaded::AtStart(AtStart::Refused { code: read, name });
        assert_eq!(refusal.why, why);
        assert!(harness.killed());
        harness.pass(DAY);
        assert_eq!(harness.heard().len(), 3);
        assert!(harness.heard()[2].contains("\"stop\""));
        assert_eq!(harness.host.request("late", &Value::Null), None);
    }
}

/// A plugin that exits before it acknowledges `start` is not loaded,
/// whether the host finds its output closed or its input.
#[test]
fn a_plugin_that_exits_before_it_acknowledges_start_is_not_loaded() {
    let plugin = StandIn::exact().start(Start::Exits);
    let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
    harness.greet();
    harness.turn();
    assert_eq!(harness.not_loaded(), "it exited unexpectedly");
    assert_eq!(
        harness.host.state(),
        &State::NotLoaded(AtStart::Exited.into())
    );
    assert!(harness.killed());

    let mut harness = Harness::start(StandIn::exact(), Role::Web, EVERYTHING);
    harness.plugin.borrow_mut().exit();
    harness.turn();
    assert_eq!(harness.not_loaded(), "it exited unexpectedly");
    assert_eq!(
        harness.host.state(),
        &State::NotLoaded(AtStart::Exited.into())
    );
    assert!(harness.killed());
    assert_eq!(harness.heard().len(), 1);
}

/// WIRE-08: a `state`, a prompt and a `ready` before `start` is
/// acknowledged are protocol violations: the host kills the plugin, and
/// the acknowledgement after them is not read.
#[test]
fn wire_08_a_message_before_start_is_acknowledged_breaks_the_contract() {
    for early in [
        json!({"jsonrpc": "2.0", "method": "state", "params": {"state": "up"}}),
        json!({"jsonrpc": "2.0", "method": "state"}),
        json!({"jsonrpc": "2.0", "id": 1, "method": "show", "params": {"text": "hi"}}),
        json!({"jsonrpc": "2.0", "id": 9, "method": "ask", "params": {"text": "hi"}}),
        json!({"jsonrpc": "2.0", "method": "ready"}),
    ] {
        let plugin = StandIn::exact().start(Start::Silent);
        let mut harness = Harness::start(plugin, Role::Hub, EVERYTHING);
        harness.greet();
        let ack = json!({"jsonrpc": "2.0", "id": 2, "result": {}});
        let events = harness.says(format!("{early}\n{ack}\n").as_bytes());
        assert!(events.is_empty());
        assert_eq!(
            harness.host.state(),
            &State::Broken(Violation::OutOfOrder),
            "{early}"
        );
        assert!(harness.killed());
        harness.pass(DAY);
        assert_eq!(harness.heard().len(), 2, "{early}");
    }
}

/// Before `start` is acknowledged the growth rules still hold: a request
/// the host does not know gets "method not found", and an unknown
/// notification and an answer to no open request are ignored. The host
/// itself asks nothing, so it sends no `resolve`.
#[test]
fn before_start_is_acknowledged_unknown_messages_are_not_violations() {
    let plugin = StandIn::exact().start(Start::Silent);
    let mut harness = Harness::start(plugin, Role::Hub, EVERYTHING);
    harness.greet();
    let events = harness.says(
        b"{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"later\"}\n\
          {\"jsonrpc\":\"2.0\",\"method\":\"later\"}\n\
          {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n\
          {\"jsonrpc\":\"2.0\",\"id\":77,\"result\":{}}\n",
    );
    assert!(events.is_empty());
    assert_eq!(harness.host.state(), &State::Unacknowledged);
    assert_eq!(harness.host.request("resolve", &json!({})), None);
    let heard = harness.heard();
    assert_eq!(heard.len(), 3);
    assert!(heard[2].contains("\"id\":4,\"error\":{\"code\":-32601"));
    harness.plugin.borrow_mut().acknowledge();
    harness.turn();
    assert_eq!(harness.host.state(), &LOADED);
    assert_eq!(harness.host.request("resolve", &json!({})), Some(3));
}

/// WIRE-08: once `start` is acknowledged, the same messages break
/// nothing.
#[test]
fn after_start_is_acknowledged_the_same_messages_are_in_order() {
    let mut harness = Harness::loaded(StandIn::exact());
    harness.says(
        b"{\"jsonrpc\":\"2.0\",\"method\":\"state\",\"params\":{\"state\":\"starting\"}}\n\
          {\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"show\",\"params\":{\"text\":\"hi\"}}\n\
          {\"jsonrpc\":\"2.0\",\"method\":\"ready\"}\n",
    );
    assert_eq!(harness.host.state(), &LOADED);
    assert!(!harness.killed());
}
