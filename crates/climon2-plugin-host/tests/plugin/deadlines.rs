//! HST-04 at the Fault layer: a real plugin program that never answers.
//! Each wait is given up on at its deadline on the test's clock, no turn
//! waits for the plugin, and the plugin is gone afterwards.
use crate::support::{Kept, MILLISECOND, Scenario, sentence};
use climon2_plugin_host::{
    Event, HELLO_WITHIN, MOST_UNWRITTEN, RESOLVE_WITHIN, START_WITHIN, Serving, Standing, State,
    Unresolved,
};
use climon2_plugin_stand_in::{Behaviour, Hello, Resolve, Start};

/// Whether the plugin's process is at `state` with its host.
fn at(plugin: &mut Kept, state: &State) -> bool {
    plugin.host().is_some_and(|host| host.state() == state)
}

#[test]
fn hst_04_a_plugin_that_never_answers_hello_is_given_up_on_at_ten_seconds() {
    let mut scenario = Scenario::installed();
    let silent = Behaviour::exact().hello(Hello::Silent);
    scenario.stand_in.next(silent);
    let mut plugin = scenario.start(Serving::Web { port: 8080 });
    let run = scenario.stand_in.wait_for_run(1);
    run.wait_for_message("hello");

    scenario.later(HELLO_WITHIN - MILLISECOND);
    scenario.turn(&mut plugin);
    assert!(at(&mut plugin, &State::Greeting));

    scenario.later(MILLISECOND);
    scenario.turn(&mut plugin);
    assert_eq!(sentence(&plugin), "it did not answer within 10 seconds");
    // It is stopped as any other is, and obeys.
    scenario.finish(&mut plugin);
    run.wait_until_gone();
}

#[test]
fn hst_04_a_plugin_that_never_acknowledges_start_is_given_up_on_at_ten_seconds() {
    let mut scenario = Scenario::installed();
    let silent = Behaviour::exact().start(Start::Silent);
    scenario.stand_in.next(silent);
    let mut plugin = scenario.start(Serving::Web { port: 8080 });
    scenario.until(&mut plugin, "`start` to be sent", |plugin, _| {
        at(plugin, &State::Unacknowledged)
    });
    let run = scenario.stand_in.wait_for_run(1);
    run.wait_for_message("start");

    scenario.later(START_WITHIN - MILLISECOND);
    scenario.turn(&mut plugin);
    assert!(at(&mut plugin, &State::Unacknowledged));

    scenario.later(MILLISECOND);
    scenario.turn(&mut plugin);
    assert_eq!(sentence(&plugin), "it did not answer within 10 seconds");
    scenario.finish(&mut plugin);
    run.wait_until_gone();
}

#[test]
fn hst_04_a_resolve_that_is_never_answered_is_given_up_on_at_thirty_seconds() {
    let mut scenario = Scenario::installed();
    let silent = Behaviour::exact().resolving(Resolve::Silent);
    scenario.stand_in.next(silent);
    let (mut plugin, run) = scenario.loaded_for(Serving::Hub);
    let mut host = plugin.host().unwrap();
    assert!(host.resolve(scenario.now, 7, "relay.example:4455", "a relay"));
    run.wait_for_message("resolve");

    scenario.later(RESOLVE_WITHIN - MILLISECOND);
    assert_eq!(scenario.turn(&mut plugin), []);

    scenario.later(MILLISECOND);
    let late = Event::Resolved {
        relay: 7,
        answer: Err(Unresolved::Late),
    };
    assert_eq!(scenario.turn(&mut plugin), [late]);
    // The plugin itself is not given up on.
    assert!(plugin.host().is_some());
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
}

/// A plugin that reads no more of its input never holds a turn up. The
/// host keeps what it has not taken, up to 1,048,576 bytes; past that the
/// plugin is one that takes no input: it is killed, as a crash.
#[test]
fn hst_04_a_plugin_that_stops_reading_its_input_never_holds_the_host_up() {
    let scenario = Scenario::installed();
    scenario.stand_in.next(Behaviour::exact().deaf());
    let (mut plugin, run) = scenario.loaded_for(Serving::Hub);

    let label = "x".repeat(60_000);
    // More lines than a pipe and the host's megabyte hold together.
    let lines = 2 * MOST_UNWRITTEN / label.len();
    let mut asked = 0;
    for relay in 0..lines as u64 {
        let Some(mut host) = plugin.host() else { break };
        if host.resolve(scenario.now, relay, "relay.example:4455", &label) {
            asked += 1;
        }
        scenario.turn(&mut plugin);
    }
    let most = MOST_UNWRITTEN / label.len();
    assert!((most..lines).contains(&asked), "{asked}");
    assert!(matches!(plugin.standing(), Standing::Restarting(_)));
    run.wait_until_gone();
    plugin.stop(scenario.now);
    assert!(plugin.finished());
}
