//! HOST-05 (Host and Fault): a plugin for one role that sends the other
//! role's messages, or names another plugin, changes nothing.
use crate::support::{
    harness::{Harness, LOADED},
    stand_in::StandIn,
};
use climon2_plugin_host::{Event, Report, Role, Up};
use serde_json::{Value, json};

/// HOST-05: `ready` is the hub end's alone. From the web role and the relay
/// end it is ignored, as any notification the host does not know is.
#[test]
fn host_05_ready_outside_the_hub_end_is_ignored() {
    for role in [Role::Web, Role::Relay] {
        let mut harness = Harness::loaded_for(StandIn::exact(), role);
        harness.plugin.borrow_mut().notify("ready", &json!({}));
        assert!(harness.turn().is_empty());
        assert_eq!(harness.host.state(), &LOADED);
        assert_eq!(harness.heard().len(), 2);
    }
}

/// HOST-05: the host asks for candidates only at the hub end.
#[test]
fn host_05_only_the_hub_end_is_asked_for_candidates() {
    for role in [Role::Web, Role::Relay] {
        let mut harness = Harness::loaded_for(StandIn::exact(), role);
        let now = harness.now;
        assert!(!harness.host.resolve(now, 7, "desk.example:7420", "desk"));
        harness.host.release(7);
        assert!(harness.turn().is_empty());
        assert_eq!(harness.heard().len(), 2);
    }
}

/// HOST-05: an address of another role's shape is never kept.
#[test]
fn host_05_another_roles_addresses_are_not_kept() {
    let web = json!({"origin": "https://foo.example"});
    let dial = json!({"host": "relay.example", "port": 7420});
    for (role, address, unusable) in [
        (Role::Web, &dial, true),
        (Role::Relay, &web, true),
        (Role::Hub, &web, false),
        (Role::Hub, &dial, false),
    ] {
        let mut harness = Harness::loaded_for(StandIn::exact(), role);
        harness.states(&json!({"state": "up", "addresses": [address]}));
        let addresses = Vec::new();
        let up = Up {
            addresses,
            unusable,
        };
        assert_eq!(harness.report(), &Report::Up(up), "{address}");
    }
}

/// HOST-05: in every role a plugin that sends the host's own messages back,
/// or asks in a message or a field of its own for another plugin, is told
/// that the method is not found, or is ignored. The host says nothing else,
/// tells its caller nothing, and goes on with the plugin it has.
#[test]
fn host_05_no_message_starts_another_plugin() {
    let named = json!({"name": "ngrok", "plugin": "ngrok", "transport": "ngrok"});
    for role in [Role::Web, Role::Hub, Role::Relay] {
        let mut harness = Harness::loaded_for(StandIn::exact(), role);
        for method in ["hello", "start", "resolve", "release", "stop", "plugin"] {
            let request = json!({"jsonrpc": "2.0", "id": 5, "method": method, "params": named});
            harness.plugin.borrow_mut().send(&request);
            harness.plugin.borrow_mut().notify(method, &named);
            assert!(harness.turn().is_empty(), "{method}");
            let heard = harness.heard();
            let answer: Value = serde_json::from_str(heard.last().unwrap()).unwrap();
            assert_eq!(answer["id"], 5);
            assert_eq!(answer["error"]["data"]["code"], "unsupported", "{method}");
        }
        assert_eq!(harness.heard().len(), 2 + 6);
        let mut state = named.clone();
        state["state"] = json!("starting");
        assert_eq!(harness.states(&state), [Event::Reported]);
        assert_eq!(harness.host.state(), &LOADED);
        assert_eq!(harness.heard().len(), 2 + 6);
        assert!(!harness.killed());
    }
}
