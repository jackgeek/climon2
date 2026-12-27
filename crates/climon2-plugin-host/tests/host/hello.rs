//! WIRE-01 (Host): the first exchange, and each way it ends with the plugin
//! not loaded.
use crate::support::{
    harness::{EVERYTHING, Harness, LOADED},
    stand_in::{Hello, StandIn},
};
use climon2_plugin_host::{HELLO_WITHIN, Role, State, Violation};
use serde_json::json;
use std::time::Duration;

const MILLISECOND: Duration = Duration::from_millis(1);
const DAY: Duration = Duration::from_secs(86_400);

const NO_VERSION: &str = "it speaks no contract version this climon2 speaks";
const ANOTHER_NAME: &str = "it answered under another name";
const NO_WEB: &str = "it has no web role";
const NO_HUB: &str = "it has no link role for a hub";
const NO_RELAY: &str = "it has no link role for a relay";

/// WIRE-01: the host's first message is `hello`, with its versions, the
/// role, the end for a link and its capabilities. An exact reply is
/// accepted: the host goes on to `start`. The bytes are written here by hand.
#[test]
fn wire_01_hello_is_the_first_message_and_an_exact_reply_is_accepted() {
    for (role, said) in [
        (Role::Web, r#""role":"web""#),
        (Role::Hub, r#""role":"link","end":"hub""#),
        (Role::Relay, r#""role":"link","end":"relay""#),
    ] {
        let mut harness = Harness::start(StandIn::exact(), role, EVERYTHING);
        let hello = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"hello\",\
             \"params\":{{\"versions\":[1],{said},\"capabilities\":[]}}}}\n"
        );
        assert_eq!(harness.heard(), std::slice::from_ref(&hello));
        assert_eq!(harness.host.state(), &State::Greeting);
        assert!(harness.turn().is_empty());
        assert_eq!(harness.host.state(), &State::Unacknowledged);
        harness.pass(DAY);
        assert_eq!(harness.host.state(), &LOADED);
        assert!(!harness.killed());
        assert_eq!(harness.heard().len(), 2);
        assert_eq!(harness.heard()[0], hello);
    }
}

/// WIRE-01: a plugin that serves one role or end and says so, in the file
/// and in its reply, is accepted for it.
#[test]
fn wire_01_a_plugin_of_one_role_or_end_is_accepted_for_it() {
    for (role, file, web, link) in [
        (Role::Web, "web = true", true, &[][..]),
        (Role::Hub, "link = [\"hub\"]", false, &["hub"][..]),
        (Role::Relay, "link = [\"relay\"]", false, &["relay"][..]),
    ] {
        let plugin = StandIn::exact().supporting(web, link);
        let mut harness = Harness::start(plugin, role, file);
        harness.turn();
        assert_eq!(harness.host.state(), &State::Unacknowledged, "{file}");
    }
}

/// WIRE-01: a reply that offers more than the metadata file claims is
/// accepted, words the host does not know among it.
#[test]
fn wire_01_a_reply_that_offers_more_than_the_file_is_accepted() {
    let plugin = StandIn::exact().hello(Hello::With("link", json!(["hub", "relay", "moon", 4])));
    let mut harness = Harness::start(plugin, Role::Web, "web = true");
    harness.turn();
    assert_eq!(harness.host.state(), &State::Unacknowledged);
    assert!(!harness.killed());
}

/// TLK-12 (Host): what a plugin offers is what its accepted reply says, not
/// its metadata file: a relay suggests its plugin to a hub only when the
/// reply has a hub end. A refused plugin offers nothing.
#[test]
fn tlk_12_a_plugin_offers_the_roles_its_reply_names() {
    let relay_only = "link = [\"relay\"]";
    for (link, hub) in [(&["relay"][..], false), (&["hub", "relay"][..], true)] {
        let plugin = StandIn::exact().supporting(false, link);
        let mut harness = Harness::start(plugin, Role::Relay, relay_only);
        assert!(!harness.host.offers(Role::Relay), "nothing is accepted yet");
        harness.turn();
        assert_eq!(harness.host.state(), &State::Unacknowledged);
        assert!(harness.host.offers(Role::Relay));
        assert!(!harness.host.offers(Role::Web));
        assert_eq!(harness.host.offers(Role::Hub), hub, "{link:?}");
    }
    let plugin = StandIn::exact().supporting(true, &["hub"]);
    let mut harness = Harness::start(plugin, Role::Relay, relay_only);
    harness.turn();
    assert_eq!(harness.not_loaded(), NO_RELAY);
    assert!(!harness.host.offers(Role::Hub));
}

/// What the host says of a plugin started for `role` with the metadata
/// file `file`, once it has been stopped at the first exchange. It checks
/// that the plugin was stopped and is never spoken to again.
fn refused(plugin: StandIn, role: Role, file: &str) -> String {
    let mut harness = Harness::start(plugin, role, file);
    harness.turn();
    let sentence = harness.not_loaded();
    assert!(harness.killed(), "{sentence}");
    harness.pass(DAY);
    assert_eq!(harness.not_loaded(), sentence);
    // After `hello` it heard `stop` at most, and one that had exited not
    // even that.
    let after = &harness.heard()[1..];
    assert!(after.len() <= 1, "{sentence}");
    assert!(after.iter().all(|line| line.contains("\"stop\"")));
    assert!(!harness.asks(7));
    assert_eq!(harness.heard().len(), after.len() + 1);
    sentence
}

/// WIRE-01: a version the host did not offer, or none it can read, is not
/// loaded.
#[test]
fn wire_01_a_version_the_host_did_not_offer_is_refused() {
    for hello in [
        Hello::With("version", json!(2)),
        Hello::With("version", json!(0)),
        Hello::With("version", json!("1")),
        Hello::With("version", json!(1.0)),
        Hello::With("version", json!([1])),
        Hello::Without("version"),
    ] {
        let plugin = StandIn::exact().hello(hello.clone());
        assert_eq!(
            refused(plugin, Role::Web, EVERYTHING),
            NO_VERSION,
            "{hello:?}"
        );
    }
}

/// WIRE-01: a reply under another name than the one the plugin was started
/// under, or under none, is not loaded.
#[test]
fn wire_01_a_reply_under_another_name_is_refused() {
    for hello in [
        Hello::With("name", json!("bar")),
        Hello::With("name", json!("foo ")),
        Hello::With("name", json!(["foo"])),
        Hello::Without("name"),
    ] {
        let plugin = StandIn::exact().hello(hello.clone());
        assert_eq!(
            refused(plugin, Role::Web, EVERYTHING),
            ANOTHER_NAME,
            "{hello:?}"
        );
    }
}

/// WIRE-01: a reply that lacks the role or end the plugin was started for
/// is not loaded, with the sentence for that role or end.
#[test]
fn wire_01_a_reply_that_lacks_the_wanted_role_or_end_is_refused() {
    for (role, web, link, sentence) in [
        (Role::Web, false, &["hub", "relay"][..], NO_WEB),
        (Role::Hub, true, &["relay"][..], NO_HUB),
        (Role::Relay, true, &["hub"][..], NO_RELAY),
    ] {
        let plugin = StandIn::exact().supporting(web, link);
        assert_eq!(refused(plugin, role, EVERYTHING), sentence);
    }
}

/// WIRE-01: a role field that is missing or of another type offers
/// nothing: it is never read as "any".
#[test]
fn wire_01_a_role_field_that_is_missing_or_mistyped_offers_nothing() {
    for (role, hello, sentence) in [
        (Role::Web, Hello::Without("web"), NO_WEB),
        (Role::Web, Hello::With("web", json!("true")), NO_WEB),
        (Role::Web, Hello::With("web", json!(1)), NO_WEB),
        (Role::Hub, Hello::Without("link"), NO_HUB),
        (Role::Hub, Hello::With("link", json!("hub")), NO_HUB),
        (Role::Hub, Hello::With("link", json!(true)), NO_HUB),
        (
            Role::Relay,
            Hello::With("link", json!({"relay": true})),
            NO_RELAY,
        ),
    ] {
        let plugin = StandIn::exact().hello(hello.clone());
        assert_eq!(refused(plugin, role, EVERYTHING), sentence, "{hello:?}");
    }
}

/// WIRE-01: a reply that lacks a role or end the metadata file claims is
/// not loaded, though the plugin was started for one the reply has.
#[test]
fn wire_01_a_reply_that_lacks_what_the_file_claims_is_refused() {
    for (role, web, link, sentence) in [
        (Role::Hub, false, &["hub", "relay"][..], NO_WEB),
        (Role::Web, true, &["relay"][..], NO_HUB),
        (Role::Web, true, &["hub"][..], NO_RELAY),
        (Role::Relay, false, &["relay"][..], NO_WEB),
    ] {
        let plugin = StandIn::exact().supporting(web, link);
        assert_eq!(refused(plugin, role, EVERYTHING), sentence);
    }
}

/// WIRE-01: a result that is no object has none of the fields.
#[test]
fn wire_01_a_result_that_is_no_object_is_refused() {
    for result in [json!(null), json!(1), json!("foo"), json!([1, "foo", true])] {
        let reply = json!({"jsonrpc": "2.0", "id": 1, "result": result});
        let plugin = StandIn::exact().hello(Hello::Raw(format!("{reply}\n").into_bytes()));
        assert_eq!(refused(plugin, Role::Web, EVERYTHING), NO_VERSION);
    }
}

/// WIRE-01: the plugin that knows no offered version answers
/// `unsupported-version` and exits. Its own words follow the host's
/// sentence, in quotes.
#[test]
fn wire_01_a_plugin_that_knows_no_offered_version_is_not_loaded() {
    let plugin = StandIn::exact().hello(Hello::Error("unsupported-version", "I speak 2 and 3"));
    assert_eq!(
        refused(plugin, Role::Web, EVERYTHING),
        format!("{NO_VERSION}; the plugin says \"I speak 2 and 3\"")
    );
    let plugin = StandIn::exact().hello(Hello::Error("unsupported-version", ""));
    assert_eq!(refused(plugin, Role::Web, EVERYTHING), NO_VERSION);
}

/// WIRE-01: any other error in answer to `hello` leaves the plugin not
/// loaded too, whatever code it carries.
#[test]
fn wire_01_any_other_error_at_hello_is_not_loaded() {
    for code in [
        "internal",
        "unsupported",
        "not-ready",
        "bad-options",
        "nope",
    ] {
        let plugin = StandIn::exact().hello(Hello::Error(code, "no"));
        assert_eq!(
            refused(plugin, Role::Web, EVERYTHING),
            "the plugin failed; the plugin says \"no\"",
            "{code}"
        );
    }
}

/// WIRE-01: silence is given up on at 10 seconds on the test's clock, and
/// not one millisecond sooner.
#[test]
fn wire_01_silence_is_given_up_on_at_ten_seconds() {
    assert_eq!(HELLO_WITHIN, Duration::from_secs(10));
    let plugin = StandIn::exact().hello(Hello::Silent);
    let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
    harness.pass(Duration::from_secs(10) - MILLISECOND);
    assert_eq!(harness.host.state(), &State::Greeting);
    assert!(!harness.killed());
    harness.pass(MILLISECOND);
    assert_eq!(harness.not_loaded(), "it did not answer within 10 seconds");
    assert!(harness.killed());
    harness.pass(DAY);
    assert_eq!(harness.heard().len(), 2);
    assert!(harness.heard()[1].contains("\"stop\""));
}

/// WIRE-01: a reply one millisecond short of the bound is accepted, and
/// once `start` is acknowledged the host waits for nothing.
#[test]
fn wire_01_a_reply_just_within_ten_seconds_is_accepted() {
    let plugin = StandIn::exact().hello(Hello::Silent);
    let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
    harness.pass(Duration::from_secs(10) - MILLISECOND);
    let reply = json!({"jsonrpc": "2.0", "id": 1, "result":
        {"version": 1, "name": "foo", "web": true, "link": ["hub", "relay"]}});
    harness.plugin.borrow_mut().send(&reply);
    harness.greet();
    harness.turn();
    assert_eq!(harness.host.state(), &LOADED);
    harness.pass(DAY);
    assert_eq!(harness.host.state(), &LOADED);
    assert!(!harness.killed());
}

/// WIRE-01: a plugin that exits before it replies is not loaded, whether
/// the host finds its output closed or its input.
#[test]
fn wire_01_a_plugin_that_exits_before_its_reply_is_not_loaded() {
    let plugin = StandIn::exact().hello(Hello::Exits);
    assert_eq!(
        refused(plugin, Role::Web, EVERYTHING),
        "it exited unexpectedly"
    );

    let mut gone = StandIn::exact();
    gone.exit();
    let harness = Harness::start(gone, Role::Web, EVERYTHING);
    assert_eq!(harness.not_loaded(), "it exited unexpectedly");
    assert!(harness.killed());
    assert!(harness.heard().is_empty());
}

/// Before its reply to `hello` a plugin sends nothing else: anything else
/// is a protocol violation, and the reply after it is not read.
#[test]
fn a_message_before_the_reply_to_hello_breaks_the_contract() {
    for early in [
        json!({"jsonrpc": "2.0", "method": "state", "params": {"state": "up"}}),
        json!({"jsonrpc": "2.0", "id": 1, "method": "show", "params": {"text": "hi"}}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {}}),
    ] {
        let plugin = StandIn::exact().hello(Hello::Silent);
        let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
        let reply = json!({"jsonrpc": "2.0", "id": 1, "result":
            {"version": 1, "name": "foo", "web": true, "link": ["hub", "relay"]}});
        harness.says(format!("{early}\n{reply}\n").as_bytes());
        assert_eq!(harness.host.state(), &State::Broken(Violation::OutOfOrder));
        assert_eq!(Violation::OutOfOrder.to_string(), "it broke the contract");
        assert!(harness.killed());
        assert_eq!(harness.heard().len(), 1, "{early}");
    }
}
