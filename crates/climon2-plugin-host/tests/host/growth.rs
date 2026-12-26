//! WIRE-03 (Host): the growth rules fixed at version 1, as the host keeps
//! them.
use crate::support::{
    harness::{EVERYTHING, Harness, LOADED},
    stand_in::{Hello, StandIn},
};
use climon2_plugin_host::{Role, State, Violation};
use serde_json::json;

/// WIRE-03: fields the host does not know are ignored, in the envelope, in
/// a result and in an error.
#[test]
fn wire_03_unknown_fields_are_ignored() {
    let reply = json!({
        "jsonrpc": "2.0", "id": 1, "later": {"id": "x"}, "params": [1],
        "result": {"version": 1, "name": "foo", "web": true, "link": ["hub", "relay"],
            "capabilities": [], "later": true, "names": ["bar"]},
    });
    let plugin = StandIn::exact().hello(Hello::Raw(format!("{reply}\n").into_bytes()));
    let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
    harness.greet();
    harness.turn();
    assert_eq!(harness.host.state(), &LOADED);
}

/// WIRE-03: a request the host does not know gets JSON-RPC's "method not
/// found", with the code `unsupported` from the contract's list. The bytes
/// are written here by hand.
#[test]
fn wire_03_an_unknown_request_gets_method_not_found() {
    let mut harness = Harness::loaded(StandIn::exact());
    harness.says(b"{\"jsonrpc\":\"2.0\",\"id\":-7,\"method\":\"later\",\"params\":{\"a\":1}}\n");
    harness.says(b"{\"id\":9007199254740993,\"method\":\"later\",\"jsonrpc\":\"2.0\"}\n");
    let not_found = |id: &str| {
        format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"error\":{{\"code\":-32601,\
             \"message\":\"Method not found\",\"data\":{{\"code\":\"unsupported\"}}}}}}\n"
        )
    };
    assert_eq!(
        harness.heard()[2..],
        [not_found("-7"), not_found("9007199254740993")]
    );
    assert_eq!(harness.host.state(), &LOADED);
    assert!(!harness.killed());
}

/// WIRE-03: a notification the host does not know is ignored: it answers
/// nothing and goes on.
#[test]
fn wire_03_an_unknown_notification_is_ignored() {
    let mut harness = Harness::loaded(StandIn::exact());
    let events = harness.says(b"{\"jsonrpc\":\"2.0\",\"method\":\"later\",\"params\":{\"a\":1}}\n");
    assert!(events.is_empty());
    assert_eq!(harness.heard().len(), 2);
    assert_eq!(harness.host.state(), &LOADED);
}

/// WIRE-03: a message without a field the envelope requires is an error:
/// the host cannot tell what it is, so it is a protocol violation.
#[test]
fn wire_03_a_missing_required_field_of_the_envelope_is_an_error() {
    for line in [
        r#"{"id":1,"result":{"version":1,"name":"foo","web":true,"link":["hub","relay"]}}"#,
        r#"{"jsonrpc":"2.0","result":{"version":1,"name":"foo","web":true,"link":["hub","relay"]}}"#,
        r#"{"jsonrpc":"2.0","id":1}"#,
        r#"{"jsonrpc":"2.0"}"#,
        r#"{}"#,
        r#"{"jsonrpc":"1.0","id":1,"result":{}}"#,
        r#"{"jsonrpc":2.0,"id":1,"result":{}}"#,
        r#"{"jsonrpc":"2.0","method":5}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":null}"#,
    ] {
        let plugin = StandIn::exact().hello(Hello::Raw(format!("{line}\n").into_bytes()));
        let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
        harness.turn();
        assert_eq!(
            harness.host.state(),
            &State::Broken(Violation::NotAMessage),
            "{line}"
        );
        assert!(harness.killed(), "{line}");

        let mut harness = Harness::loaded(StandIn::exact());
        harness.says(format!("{line}\n").as_bytes());
        assert_eq!(
            harness.host.state(),
            &State::Broken(Violation::NotAMessage),
            "{line}"
        );
    }
}

/// WIRE-03: the host uses no capability the plugin did not announce.
/// Version 1 has none, so whatever a plugin announces, known to nobody or
/// not a list at all, the host writes the same bytes.
#[test]
fn wire_03_the_host_uses_no_capability_a_plugin_did_not_announce() {
    let mut written = Vec::new();
    for hello in [
        Hello::Exact,
        Hello::Without("capabilities"),
        Hello::With("capabilities", json!(["later", "resolve-faster"])),
        Hello::With("capabilities", json!("all")),
    ] {
        let mut harness = Harness::loaded(StandIn::exact().hello(hello));
        harness.says(b"{\"jsonrpc\":\"2.0\",\"method\":\"later\"}\n");
        written.push(harness.heard());
    }
    assert!(
        written
            .iter()
            .all(|heard| heard == &written[0] && heard.len() == 2)
    );
}
