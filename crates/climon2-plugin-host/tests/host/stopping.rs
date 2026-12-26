//! WIRE-11, WIRE-08's message after `stop` and HST-04's last silence
//! (Host): the host stops a plugin with `stop` and a closed standard
//! input, waits 5 seconds on the test's clock, then kills it and
//! everything it started. A crash and a contract break are killed at once.
use crate::support::{
    harness::{EVERYTHING, Harness, LOADED},
    stand_in::{Hello, Resolve, StandIn, Start, Stop},
};
use climon2_plugin_host::{
    AtHello, AtStart, Event, HELLO_WITHIN, RESOLVE_WITHIN, Role, START_WITHIN, STOP_WITHIN, State,
    Unresolved, Violation,
};
use serde_json::{Value, json};
use std::time::Duration;

const MILLISECOND: Duration = Duration::from_millis(1);
const DAY: Duration = Duration::from_secs(86_400);

/// The host's last message, written here by hand.
const STOP: &str = "{\"jsonrpc\":\"2.0\",\"method\":\"stop\"}\n";

/// The plugin was sent `stop` as the host's last line, and then its
/// standard input was closed.
fn stopped(harness: &Harness, lines: usize) {
    assert_eq!(harness.heard().len(), lines);
    assert_eq!(harness.heard()[lines - 1], STOP);
    assert!(harness.plugin.borrow().closed);
}

/// WIRE-11: the host sends `stop` and closes standard input. An exact
/// plugin takes down what it started and exits, and the host then ends
/// what is left of it without waiting out the 5 seconds.
#[test]
fn wire_11_an_exact_plugin_is_stopped_with_stop_and_a_closed_input() {
    let mut harness = Harness::loaded(StandIn::exact().with_child());
    assert!(harness.child());
    harness.host.stop(harness.now);
    stopped(&harness, 3);
    assert_eq!(harness.host.state(), &State::Stopped);
    assert!(!harness.child());
    assert!(!harness.killed());
    assert!(!harness.host.finished());
    assert!(harness.turn().is_empty());
    assert!(harness.killed());
    assert!(harness.host.finished());
    assert!(harness.pass(DAY).is_empty());
    assert_eq!(harness.host.state(), &State::Stopped);
    assert_eq!(harness.heard().len(), 3);
}

/// WIRE-11: a plugin that ignores `stop` but ends when its standard input
/// closes is stopped the same way.
#[test]
fn wire_11_a_closed_input_alone_stops_a_plugin() {
    let plugin = StandIn::exact().stop(Stop::AtClose).with_child();
    let mut harness = Harness::loaded(plugin);
    harness.host.stop(harness.now);
    stopped(&harness, 3);
    assert!(!harness.child());
    assert!(!harness.killed());
    harness.turn();
    assert!(harness.killed());
    assert!(harness.host.finished());
}

/// WIRE-11 and HST-04: a plugin that ignores both, and the process it
/// started, are killed at 5 seconds on the test's clock and not a
/// millisecond before. The 5 seconds run from the stop, whenever the last
/// turn was.
#[test]
fn wire_11_a_plugin_that_ignores_both_is_killed_at_five_seconds() {
    assert_eq!(STOP_WITHIN, Duration::from_secs(5));
    let plugin = StandIn::exact().stop(Stop::Ignores).with_child();
    let mut harness = Harness::loaded(plugin);
    let now = harness.later(Duration::from_secs(3));
    harness.host.stop(now);
    stopped(&harness, 3);
    assert_eq!(harness.host.state(), &State::Stopped);
    harness.pass(STOP_WITHIN - MILLISECOND);
    assert!(!harness.killed());
    assert!(harness.child());
    assert!(!harness.host.finished());
    harness.pass(MILLISECOND);
    assert!(harness.killed());
    assert!(!harness.child());
    assert!(harness.host.finished());
    assert_eq!(harness.host.state(), &State::Stopped);
    harness.pass(DAY);
    assert_eq!(harness.heard().len(), 3);
}

/// A second stop changes nothing: no second `stop`, and the 5 seconds
/// still run from the first.
#[test]
fn stopping_twice_is_stopping_once() {
    let mut harness = Harness::loaded(StandIn::exact().stop(Stop::Ignores));
    harness.host.stop(harness.now);
    harness.pass(Duration::from_secs(4));
    harness.host.stop(harness.now);
    assert_eq!(harness.heard().len(), 3);
    harness.pass(Duration::from_secs(1) - MILLISECOND);
    assert!(!harness.killed());
    harness.pass(MILLISECOND);
    assert!(harness.killed());
    harness.host.stop(harness.now);
    harness.host.kill();
    assert_eq!(harness.heard().len(), 3);
}

/// WIRE-11: a kill with no warning ends the plugin and what it started
/// at once. Nothing is written first, and nothing is read after.
#[test]
fn wire_11_a_kill_without_warning_leaves_nothing_behind() {
    let plugin = StandIn::exact().stop(Stop::Ignores).with_child();
    let mut harness = Harness::loaded(plugin);
    harness.host.kill();
    assert!(harness.killed());
    assert!(!harness.child());
    assert!(harness.host.finished());
    assert_eq!(harness.host.state(), &State::Stopped);
    assert_eq!(harness.heard().len(), 2);
    assert!(!harness.plugin.borrow().closed);
    assert!(harness.pass(DAY).is_empty());
    assert_eq!(harness.host.request("late", &Value::Null), None);
}

/// A plugin being stopped can be killed before its 5 seconds are up.
#[test]
fn a_stopping_plugin_can_be_killed_at_once() {
    let plugin = StandIn::exact().stop(Stop::Ignores).with_child();
    let mut harness = Harness::loaded(plugin);
    harness.host.stop(harness.now);
    harness.pass(Duration::from_secs(1));
    assert!(!harness.killed());
    harness.host.kill();
    assert!(harness.killed());
    assert!(!harness.child());
    assert_eq!(harness.host.state(), &State::Stopped);
}

/// A plugin is stopped the same way before it has replied to `hello` and
/// before it has acknowledged `start`.
#[test]
fn a_plugin_is_stopped_at_any_point_of_the_first_exchange() {
    let plugin = StandIn::exact().hello(Hello::Silent).stop(Stop::Ignores);
    let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
    harness.host.stop(harness.now);
    stopped(&harness, 2);
    assert_eq!(harness.host.state(), &State::Stopped);
    // The reply to `hello` it still owed is not waited for.
    harness.pass(STOP_WITHIN - MILLISECOND);
    assert!(!harness.killed());
    harness.pass(MILLISECOND);
    assert!(harness.killed());
    harness.pass(HELLO_WITHIN);
    assert_eq!(harness.host.state(), &State::Stopped);

    let plugin = StandIn::exact().start(Start::Silent);
    let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
    harness.greet();
    harness.host.stop(harness.now);
    stopped(&harness, 3);
    harness.turn();
    assert!(harness.killed());
    harness.pass(START_WITHIN);
    assert_eq!(harness.host.state(), &State::Stopped);
}

/// WIRE-08: after `stop` the host reads nothing more. A line that would
/// break the contract, a request and a `state` notice are all dropped
/// unread: no event, no answer, and the plugin's time to exit unchanged.
#[test]
fn wire_08_after_stop_the_host_reads_nothing_more() {
    let mut harness = Harness::loaded(StandIn::exact().stop(Stop::Ignores));
    harness.host.stop(harness.now);
    let ask = json!({"jsonrpc": "2.0", "id": 9, "method": "ask", "params": {"text": "?"}});
    let state = json!({"jsonrpc": "2.0", "method": "state", "params": {"state": "up"}});
    let answer = json!({"jsonrpc": "2.0", "id": 3, "result": {}});
    for late in [
        b"not a message\n".to_vec(),
        b"a carriage return\r\n".to_vec(),
        format!("{ask}\n").into_bytes(),
        format!("{state}\n").into_bytes(),
        format!("{answer}\n").into_bytes(),
    ] {
        assert!(harness.says(&late).is_empty());
        assert_eq!(harness.host.state(), &State::Stopped);
        assert_eq!(harness.heard().len(), 3);
        assert!(!harness.killed());
    }
    assert_eq!(harness.host.request("late", &Value::Null), None);
    harness.pass(STOP_WITHIN - MILLISECOND);
    assert!(!harness.killed());
    harness.pass(MILLISECOND);
    assert!(harness.killed());
}

/// WIRE-08: a request the host had open when it stopped the plugin gets
/// no event, even if the plugin answers it.
#[test]
fn wire_08_an_answer_after_stop_is_not_read() {
    let mut harness = Harness::loaded(StandIn::exact().holding().stop(Stop::Ignores));
    let id = harness.host.request("resolve", &Value::Null).unwrap();
    harness.host.stop(harness.now);
    let answer = json!({"jsonrpc": "2.0", "id": id, "result": {}});
    assert!(harness.says(format!("{answer}\n").as_bytes()).is_empty());
}

/// WIRE-01, WIRE-05 and HST-04: a plugin the host does not go on with is
/// stopped as any other is. It is `Not loaded` from the refusal on, and a
/// plugin that ignores the stop is killed 5 seconds after it and not a
/// millisecond before.
#[test]
fn a_refused_plugin_is_stopped_then_killed_at_five_seconds() {
    let unnamed = StandIn::exact().hello(Hello::With("name", json!("bar")));
    let refusing = StandIn::exact().start(Start::Error("bad-options", "no"));
    for (plugin, lines) in [(unnamed, 2), (refusing, 3)] {
        let mut harness = Harness::start(plugin.stop(Stop::Ignores), Role::Web, EVERYTHING);
        harness.turn();
        harness.turn();
        let refused = harness.host.state().clone();
        assert!(matches!(refused, State::NotLoaded(_)));
        stopped(&harness, lines);
        harness.pass(STOP_WITHIN - MILLISECOND);
        assert!(!harness.killed());
        assert!(!harness.host.finished());
        harness.pass(MILLISECOND);
        assert!(harness.killed());
        assert!(harness.host.finished());
        assert_eq!(harness.host.state(), &refused);
        // Stopping or killing it again leaves the reason as it is.
        harness.host.stop(harness.now);
        harness.host.kill();
        assert_eq!(harness.host.state(), &refused);
    }
}

/// HST-04: a plugin that never answers `hello`, or never acknowledges
/// `start`, and then ignores `stop` and its closed input: each silence is
/// given up on at its own deadline on the test's clock, and the last ends
/// in a kill.
#[test]
fn hst_04_each_silence_is_given_up_on_at_its_deadline() {
    let mute = StandIn::exact().hello(Hello::Silent);
    let unacknowledging = StandIn::exact().start(Start::Silent);
    let hello: State = State::NotLoaded(AtHello::NoAnswer.into());
    let start: State = State::NotLoaded(AtStart::NoAnswer.into());
    for (plugin, within, lines, refused) in [
        (mute, HELLO_WITHIN, 2, hello),
        (unacknowledging, START_WITHIN, 3, start),
    ] {
        let plugin = plugin.stop(Stop::Ignores).with_child();
        let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
        harness.turn();
        harness.pass(within - MILLISECOND);
        assert_eq!(harness.heard().len(), lines - 1);
        harness.pass(MILLISECOND);
        assert_eq!(harness.host.state(), &refused);
        stopped(&harness, lines);
        harness.pass(STOP_WITHIN - MILLISECOND);
        assert!(!harness.killed());
        assert!(harness.child());
        harness.pass(MILLISECOND);
        assert!(harness.killed());
        assert!(!harness.child());
        assert_eq!(harness.host.state(), &refused);
    }
}

/// HST-04: the host stays responsive. While one plugin is silent at each
/// point, through every deadline, each turn returns and another plugin's
/// requests are answered in the turn their answers arrive.
#[test]
fn hst_04_a_silent_plugin_holds_nothing_else_up() {
    let silent = StandIn::exact().start(Start::Silent).stop(Stop::Ignores);
    let mut silent = Harness::start(silent, Role::Web, EVERYTHING);
    let mut other = Harness::loaded(StandIn::exact());
    let mut answered = 0;
    for _ in 0..40 {
        silent.pass(Duration::from_millis(500));
        let id = other.host.request("resolve", &Value::Null).unwrap();
        let events = other.pass(Duration::from_millis(500));
        assert!(matches!(
            events[..],
            [climon2_plugin_host::Event::Answered { id: got, .. }] if got == id
        ));
        answered += 1;
    }
    assert_eq!(answered, 40);
    assert!(silent.killed());
    assert_eq!(other.host.state(), &LOADED);
}

/// A plugin that crashed is killed at once, so what it started does not
/// outlive it, and it is sent no `stop`.
#[test]
fn a_crashed_plugin_is_killed_at_once_with_what_it_started() {
    let mut harness = Harness::loaded(StandIn::exact().with_child());
    harness.plugin.borrow_mut().exit();
    assert!(harness.child());
    harness.turn();
    assert_eq!(harness.host.state(), &State::Exited);
    assert!(harness.killed());
    assert!(!harness.child());
    assert!(harness.host.finished());
    assert_eq!(harness.heard().len(), 2);
    harness.host.stop(harness.now);
    assert_eq!(harness.host.state(), &State::Exited);
}

/// WIRE-13: a stray line of text on standard output is a protocol
/// violation. The plugin is killed at once with what it started: it is
/// sent no `stop` and given no time.
#[test]
fn wire_13_a_stray_line_on_standard_output_kills_the_plugin_at_once() {
    let mut harness = Harness::loaded(StandIn::exact().stop(Stop::Ignores).with_child());
    harness.says(b"Listening on port 8080\n");
    assert_eq!(harness.host.state(), &State::Broken(Violation::NotJson));
    assert!(harness.killed());
    assert!(!harness.child());
    assert!(harness.host.finished());
    assert_eq!(harness.heard().len(), 2);
    harness.host.kill();
    assert_eq!(harness.host.state(), &State::Broken(Violation::NotJson));
}

/// A plugin that exits while it is being stopped, or had exited before,
/// is not waited for.
#[test]
fn a_plugin_that_has_gone_is_not_waited_for() {
    let mut harness = Harness::loaded(StandIn::exact().stop(Stop::Ignores).with_child());
    harness.host.stop(harness.now);
    harness.pass(Duration::from_secs(2));
    harness.plugin.borrow_mut().exit();
    harness.turn();
    assert!(harness.killed());
    assert!(!harness.child());

    let mut harness = Harness::loaded(StandIn::exact().with_child());
    harness.plugin.borrow_mut().exit();
    harness.host.stop(harness.now);
    assert!(harness.killed());
    assert!(!harness.child());
    assert_eq!(harness.host.state(), &State::Stopped);
    assert_eq!(harness.heard().len(), 2);
    assert!(!harness.plugin.borrow().closed);
}

/// When `start` was acknowledged is kept, on the test's clock: it is what
/// a restart's delay is measured from.
#[test]
fn the_time_of_a_good_start_is_kept() {
    let plugin = StandIn::exact().start(Start::Silent);
    let mut harness = Harness::start(plugin, Role::Web, EVERYTHING);
    harness.greet();
    assert_eq!(harness.host.loaded_at(), None);
    harness.pass(Duration::from_secs(7));
    harness.plugin.borrow_mut().acknowledge();
    harness.pass(Duration::from_secs(2));
    assert_eq!(harness.host.loaded_at(), Some(harness.now));
    harness.pass(DAY);
    assert_eq!(harness.host.loaded_at(), Some(harness.now - DAY));
}

/// A hub-end plugin that leaves `resolve` unanswered and ignores a stop,
/// asked about the relays 7 and 8.
fn asked() -> Harness {
    let plugin = StandIn::exact().resolving(Resolve::Silent);
    let mut harness = Harness::loaded_for(plugin.stop(Stop::Ignores), Role::Hub);
    for relay in [7, 8] {
        let now = harness.now;
        assert!(
            harness
                .host
                .resolve(now, relay, "desk.example:7420", "desk")
        );
    }
    harness
}

/// The events that end the questions about the relays 7 and 8 for `why`.
fn ended(why: &Unresolved) -> [Event; 2] {
    [7, 8].map(|relay| Event::Resolved {
        relay,
        answer: Err(why.clone()),
    })
}

/// A stop and a kill end every open `resolve` at the next turn, as a
/// plugin that has gone does: no answer is waited for, a late one is not
/// read, and the plugin is told of no release.
#[test]
fn a_stop_and_a_kill_end_the_open_questions() {
    let mut harness = asked();
    harness.host.stop(harness.now);
    assert_eq!(harness.turn(), ended(&Unresolved::Gone));
    harness
        .plugin
        .borrow_mut()
        .offer(&json!([{"host": "a", "port": 1}]));
    assert!(harness.turn().is_empty());
    let now = harness.now;
    assert!(!harness.host.resolve(now, 7, "desk.example:7420", "desk"));
    harness.host.release(8);
    assert_eq!(harness.heard().len(), 5);
    assert!(harness.pass(RESOLVE_WITHIN).is_empty());
    assert!(harness.killed());

    let mut harness = asked();
    harness.host.kill();
    assert_eq!(harness.turn(), ended(&Unresolved::Gone));
    assert!(harness.pass(RESOLVE_WITHIN).is_empty());
    assert_eq!(harness.heard().len(), 4);
}

/// HST-04: a plugin that never answers `resolve` and then ignores `stop`
/// and its closed input. The question is given up on at 30 seconds on the
/// test's clock and the plugin stays loaded; the stop that follows ends in
/// a kill 5 seconds later, and neither a millisecond before.
#[test]
fn hst_04_an_unanswered_resolve_then_an_ignored_stop() {
    let mut harness = asked();
    assert!(harness.pass(RESOLVE_WITHIN - MILLISECOND).is_empty());
    assert_eq!(harness.pass(MILLISECOND), ended(&Unresolved::Late));
    assert!(matches!(harness.host.state(), State::Loaded(_)));
    assert!(!harness.killed());
    harness.host.stop(harness.now);
    stopped(&harness, 5);
    assert!(harness.pass(STOP_WITHIN - MILLISECOND).is_empty());
    assert!(!harness.killed());
    assert!(harness.pass(MILLISECOND).is_empty());
    assert!(harness.killed());
}
