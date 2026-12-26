//! WIRE-07 and TLK-01 (Host): at the hub end the host asks its plugin for
//! a relay's candidates, tells it when the relay's path is over, and hears
//! that candidates are ready.
use crate::support::{
    Installed,
    harness::{EVERYTHING, Harness, LOADED},
    name,
    stand_in::{Resolve, StandIn, Start},
};
use climon2_plugin_host::{
    Candidates, Code, Event, Fault, HostPort, MOST_CANDIDATES, Options, RESOLVE_WITHIN, Role,
    Serving, State, Unresolved, Violation,
};
use serde_json::{Value, json};
use std::time::Duration;

const MILLISECOND: Duration = Duration::from_millis(1);
const DAY: Duration = Duration::from_secs(86_400);

/// Two relays by the caller's numbers.
const DESK: u64 = 7;
const LAB: u64 = 8;

fn hub(resolve: Resolve) -> Harness {
    Harness::loaded_for(StandIn::exact().resolving(resolve), Role::Hub)
}

/// Asks about `relay`, stored as `desk.example:7420` and called `desk`.
fn ask(harness: &mut Harness, relay: u64) -> bool {
    let now = harness.now;
    harness
        .host
        .resolve(now, relay, "desk.example:7420", "desk")
}

/// The messages the host sent after `hello` and `start`.
fn sent(harness: &Harness) -> Vec<Value> {
    let heard = harness.heard();
    let lines = heard[2..].iter();
    lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The handle in the host's message number `n` after `start`.
fn handle(harness: &Harness, n: usize) -> String {
    let handle = &sent(harness)[n]["params"]["relay"];
    handle.as_str().unwrap().to_owned()
}

fn dial(host: &str, port: u16) -> HostPort {
    HostPort::read(&json!({"host": host, "port": port})).unwrap()
}

fn found(relay: u64, addresses: Vec<HostPort>) -> Event {
    let unusable = false;
    let answer = Ok(Candidates {
        addresses,
        unusable,
    });
    Event::Resolved { relay, answer }
}

fn nothing(relay: u64, why: Unresolved) -> Event {
    let answer = Err(why);
    Event::Resolved { relay, answer }
}

fn offer(harness: &Harness, host: &str) {
    let candidates = json!([{"host": host, "port": 1}]);
    harness.plugin.borrow_mut().offer(&candidates);
}

/// WIRE-07: `resolve` and `release`, byte for byte, written here by hand
/// but for the handle, which is short and plain.
#[test]
fn wire_07_resolve_and_release_name_the_relay_by_its_handle() {
    let mut harness = hub(Resolve::Exact);
    assert!(ask(&mut harness, DESK));
    let handle = handle(&harness, 0);
    assert_eq!(handle.len(), 16);
    assert!(handle.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(
        harness.turn(),
        [found(DESK, vec![dial("desk.example", 7420)])]
    );
    harness.host.release(DESK);
    assert_eq!(
        harness.heard()[2..],
        [
            format!(
                "{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"resolve\",\"params\":{{\"relay\":\
                 \"{handle}\",\"address\":\"desk.example:7420\",\"label\":\"desk\"}}}}\n"
            ),
            format!(
                "{{\"jsonrpc\":\"2.0\",\"method\":\"release\",\
                 \"params\":{{\"relay\":\"{handle}\"}}}}\n"
            ),
        ]
    );
}

/// WIRE-07: each relay has a handle of its own, which stays while its path
/// is held. After `release` the next is another, and another plugin process
/// is given others for the same relays.
#[test]
fn wire_07_a_handle_is_the_relays_own_in_one_plugin_process() {
    let mut handles = Vec::new();
    for _ in 0..2 {
        let mut harness = hub(Resolve::Exact);
        for relay in [DESK, LAB, DESK] {
            assert!(ask(&mut harness, relay));
            assert_eq!(harness.turn().len(), 1);
        }
        harness.host.release(DESK);
        assert!(ask(&mut harness, DESK));
        let (desk, lab) = (handle(&harness, 0), handle(&harness, 1));
        assert_eq!(handle(&harness, 2), desk);
        assert_eq!(handle(&harness, 3), desk, "the release");
        handles.extend([desk, lab, handle(&harness, 4)]);
    }
    let all = handles.len();
    handles.sort();
    handles.dedup();
    assert_eq!(handles.len(), all, "{handles:?}");
}

/// WIRE-07: the host never has two `resolve` requests open for one relay,
/// and another relay's is its own. Asking again meanwhile sends nothing,
/// and the one answer ends the one question.
#[test]
fn wire_07_one_relay_has_one_resolve_open() {
    let mut harness = hub(Resolve::Silent);
    assert!(ask(&mut harness, DESK));
    assert!(ask(&mut harness, DESK));
    assert!(ask(&mut harness, LAB));
    harness.pass(RESOLVE_WITHIN - MILLISECOND);
    assert!(ask(&mut harness, DESK));
    assert_eq!(sent(&harness).len(), 2);
    offer(&harness, "a");
    assert_eq!(harness.turn(), [found(DESK, vec![dial("a", 1)])]);
    assert!(ask(&mut harness, DESK));
    assert_eq!(sent(&harness).len(), 3);
    offer(&harness, "b");
    offer(&harness, "c");
    assert_eq!(
        harness.turn(),
        [
            found(LAB, vec![dial("b", 1)]),
            found(DESK, vec![dial("c", 1)])
        ]
    );
}

/// WIRE-07: `resolve` is sent only once `start` is acknowledged, whatever
/// state the transport is in after that.
#[test]
fn wire_07_no_resolve_is_sent_before_start_is_acknowledged() {
    let plugin = StandIn::exact().start(Start::Silent);
    let mut harness = Harness::start(plugin, Role::Hub, EVERYTHING);
    assert!(!ask(&mut harness, DESK));
    harness.greet();
    assert!(!ask(&mut harness, DESK));
    harness.host.release(DESK);
    assert_eq!(harness.heard().len(), 2);
    harness.plugin.borrow_mut().acknowledge();
    harness.turn();
    for state in ["starting", "sign-in-needed", "up", "retrying", "failed"] {
        harness.states(&json!({"state": state}));
        assert!(ask(&mut harness, DESK), "{state}");
        assert_eq!(harness.turn().len(), 1, "{state}");
    }
}

/// WIRE-07: of 5 candidates the first four are kept, in the plugin's
/// order, and the fifth is dropped without a word, whatever it is.
#[test]
fn wire_07_candidates_beyond_the_fourth_are_dropped() {
    assert_eq!(MOST_CANDIDATES, 4);
    let four = ["d", "10.0.0.1", "::1", "a"];
    let kept: Vec<HostPort> = four.iter().map(|host| dial(host, 9)).collect();
    for fifth in [json!({"host": "e", "port": 9}), json!("nonsense")] {
        let mut given = four.map(|host| json!({"host": host, "port": 9})).to_vec();
        given.push(fifth);
        let mut harness = hub(Resolve::Candidates(json!(given)));
        assert!(ask(&mut harness, DESK));
        assert_eq!(harness.turn(), [found(DESK, kept.clone())]);
    }
}

/// A candidate outside its shape is dropped and said to be, and the good
/// ones stay. No candidate at all is an answer too.
#[test]
fn a_candidate_outside_its_shape_is_dropped() {
    for (given, addresses, unusable) in [
        (
            json!([{"host": "a", "port": 0}, {"host": "b", "port": 1}, {"transport": "x"}]),
            vec![dial("b", 1)],
            true,
        ),
        (json!([null]), vec![], true),
        (
            json!([{"host": "a", "port": 1, "verified": true}]),
            vec![dial("a", 1)],
            false,
        ),
        (json!([]), vec![], false),
    ] {
        let mut harness = hub(Resolve::Candidates(given.clone()));
        assert!(ask(&mut harness, DESK));
        let answer = Ok(Candidates {
            addresses,
            unusable,
        });
        let relay = DESK;
        assert_eq!(
            harness.turn(),
            [Event::Resolved { relay, answer }],
            "{given}"
        );
        assert_eq!(harness.host.state(), &LOADED);
    }
}

/// WIRE-07: `not-ready` ends the question at once, and so does any other
/// error. A result without a list of candidates reads as `internal`.
#[test]
fn wire_07_an_error_ends_the_question() {
    let fault = |code, says: Option<&str>| Fault {
        code,
        says: says.map(str::to_owned),
    };
    for (resolve, read) in [
        (Resolve::Error("not-ready", ""), fault(Code::NotReady, None)),
        (
            Resolve::Error("not-signed-in", "set up a key"),
            fault(Code::NotSignedIn, Some("set up a key")),
        ),
        (
            Resolve::Candidates(json!("a:1")),
            fault(Code::Internal, None),
        ),
        (
            Resolve::Candidates(Value::Null),
            fault(Code::Internal, None),
        ),
    ] {
        let mut harness = hub(resolve);
        for _ in 0..2 {
            assert!(ask(&mut harness, DESK));
            let why = Unresolved::Refused(read.clone());
            assert_eq!(harness.turn(), [nothing(DESK, why)]);
        }
        assert_eq!(handle(&harness, 0), handle(&harness, 1));
        assert_eq!(harness.host.state(), &LOADED);
    }
}

/// WIRE-07: the host waits 30 seconds on the test's clock from the moment
/// it asked, whenever its last turn was, and not a millisecond less. The
/// late answer is discarded, and the path stays held: the relay keeps its
/// handle until `release`.
#[test]
fn wire_07_a_late_answer_is_discarded_and_the_path_stays_held() {
    assert_eq!(RESOLVE_WITHIN, Duration::from_secs(30));
    let mut harness = hub(Resolve::Silent);
    harness.now += DAY;
    assert!(ask(&mut harness, DESK));
    assert!(harness.pass(RESOLVE_WITHIN - MILLISECOND).is_empty());
    assert_eq!(harness.pass(MILLISECOND), [nothing(DESK, Unresolved::Late)]);
    offer(&harness, "late");
    assert!(harness.pass(MILLISECOND).is_empty());
    assert_eq!(harness.host.state(), &LOADED);
    assert_eq!(sent(&harness).len(), 1, "nothing is released");

    assert!(ask(&mut harness, DESK));
    assert_eq!(handle(&harness, 1), handle(&harness, 0));
    harness.host.release(DESK);
    assert_eq!(sent(&harness)[2]["method"], "release");
    assert_eq!(handle(&harness, 2), handle(&harness, 0));
}

/// WIRE-07: an answer to a question already given up on does not answer
/// the next one about the same relay.
#[test]
fn wire_07_a_late_answer_does_not_answer_the_next_question() {
    let mut harness = hub(Resolve::Silent);
    assert!(ask(&mut harness, DESK));
    harness.pass(RESOLVE_WITHIN);
    assert!(ask(&mut harness, DESK));
    offer(&harness, "old");
    assert!(harness.turn().is_empty());
    offer(&harness, "new");
    assert_eq!(harness.turn(), [found(DESK, vec![dial("new", 1)])]);
}

/// WIRE-07: an answer the host reads at 30 seconds counts, and one it
/// reads a millisecond later does not, even when it took no turn between.
#[test]
fn wire_07_an_answer_counts_up_to_the_bound() {
    for (late, event) in [
        (Duration::ZERO, found(DESK, vec![dial("a", 1)])),
        (MILLISECOND, nothing(DESK, Unresolved::Late)),
    ] {
        let mut harness = hub(Resolve::Silent);
        assert!(ask(&mut harness, DESK));
        offer(&harness, "a");
        assert_eq!(harness.pass(RESOLVE_WITHIN + late), [event]);
        assert!(harness.pass(DAY).is_empty());
    }
}

/// A caller that no longer waits releases the relay: no event comes for it,
/// not for the answer and not at the bound, and another relay's question
/// goes on.
#[test]
fn a_released_relays_question_is_abandoned() {
    let mut harness = hub(Resolve::Silent);
    assert!(ask(&mut harness, DESK));
    assert!(ask(&mut harness, LAB));
    harness.host.release(DESK);
    offer(&harness, "a");
    assert!(harness.turn().is_empty());
    assert_eq!(
        harness.pass(RESOLVE_WITHIN),
        [nothing(LAB, Unresolved::Late)]
    );
}

/// `release` is sent once for a path, and never for a relay the plugin was
/// not asked about.
#[test]
fn only_a_held_path_is_released() {
    let mut harness = hub(Resolve::Exact);
    harness.host.release(DESK);
    assert!(sent(&harness).is_empty());
    assert!(ask(&mut harness, DESK));
    harness.host.release(LAB);
    harness.host.release(DESK);
    harness.host.release(DESK);
    assert_eq!(sent(&harness).len(), 2);
}

/// A plugin that exits or breaks the contract ends every open question at
/// once, and is asked and told nothing more.
#[test]
fn a_plugin_that_goes_away_ends_its_questions() {
    for (line, state) in [
        (None, State::Exited),
        (Some("\r\n"), State::Broken(Violation::ControlByte)),
    ] {
        let mut harness = hub(Resolve::Silent);
        assert!(ask(&mut harness, DESK));
        assert!(ask(&mut harness, LAB));
        match line {
            Some(line) => harness.plugin.borrow_mut().say(line.as_bytes()),
            None => harness.plugin.borrow_mut().exit(),
        }
        let gone = [DESK, LAB].map(|relay| nothing(relay, Unresolved::Gone));
        assert_eq!(harness.turn(), gone);
        assert_eq!(harness.host.state(), &state);
        assert!(!ask(&mut harness, DESK));
        harness.host.release(LAB);
        assert!(harness.pass(DAY).is_empty());
        assert_eq!(sent(&harness).len(), 2);
    }
}

/// A plugin found gone while it is asked, or while it is told, ends the
/// question at the next turn.
#[test]
fn a_plugin_found_gone_when_asked_answers_at_the_next_turn() {
    let mut harness = hub(Resolve::Silent);
    harness.plugin.borrow_mut().exit();
    assert!(ask(&mut harness, DESK));
    assert_eq!(harness.host.state(), &State::Exited);
    harness.host.release(LAB);
    assert_eq!(harness.turn(), [nothing(DESK, Unresolved::Gone)]);

    let mut harness = hub(Resolve::Silent);
    assert!(ask(&mut harness, DESK));
    assert!(ask(&mut harness, LAB));
    harness.plugin.borrow_mut().exit();
    harness.host.release(DESK);
    assert_eq!(harness.host.state(), &State::Exited);
    harness.host.release(LAB);
    assert!(harness.turn().is_empty());
}

/// TLK-01: a plugin that records everything it is sent receives the stored
/// address, the label, a handle and its own options, and nothing else. An
/// address reaches it as it is stored, a transport address too.
#[test]
fn tlk_01_the_plugin_receives_the_address_the_label_a_handle_and_its_options() {
    let installed = Installed::new();
    installed.write_options("probe = \"mine\"\n");
    let options: Options = installed.snapshot().of(&name("foo")).unwrap();
    let plugin = StandIn::exact().resolving(Resolve::Silent);
    let mut harness = Harness::serving(plugin, Serving::Hub, EVERYTHING, options);
    harness.greet();
    harness.turn();
    let relays = [
        (DESK, "me@buildbox:7222", "the \"big\" desk"),
        (LAB, "tunnel-7f3a.euw", "lab"),
    ];
    for (relay, address, label) in relays {
        let now = harness.now;
        assert!(harness.host.resolve(now, relay, address, label));
        harness.host.release(relay);
    }
    let heard = harness.heard();
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params":
        {"versions": [1], "role": "link", "end": "hub", "capabilities": []}});
    let start = json!({"jsonrpc": "2.0", "id": 2, "method": "start", "params":
        {"options": {"probe": "mine"}}});
    let mut expected = vec![hello, start];
    for (n, (_, address, label)) in relays.into_iter().enumerate() {
        let handle = handle(&harness, 2 * n);
        expected.push(
            json!({"jsonrpc": "2.0", "id": 3 + n, "method": "resolve", "params":
            {"relay": handle, "address": address, "label": label}}),
        );
        expected.push(json!({"jsonrpc": "2.0", "method": "release", "params":
            {"relay": handle}}));
    }
    let heard: Vec<Value> = heard
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(heard, expected);
}

/// `ready` tells the host's caller that candidates are ready, with or
/// without parameters, and changes nothing else: an open question stays
/// open.
#[test]
fn ready_says_that_candidates_are_ready() {
    let mut harness = hub(Resolve::Silent);
    assert!(ask(&mut harness, DESK));
    assert_eq!(
        harness.says(b"{\"jsonrpc\":\"2.0\",\"method\":\"ready\"}\n"),
        [Event::Ready]
    );
    harness
        .plugin
        .borrow_mut()
        .notify("ready", &json!({"relay": "x"}));
    assert_eq!(harness.turn(), [Event::Ready]);
    assert!(ask(&mut harness, DESK));
    assert_eq!(sent(&harness).len(), 1);
    assert_eq!(harness.host.state(), &LOADED);
}
