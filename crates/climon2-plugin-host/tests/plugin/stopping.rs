//! WIRE-11 at the Plugin layer: stopping a real plugin program, and the
//! kill that ends its whole process group.
use crate::support::{MILLISECOND, Scenario, seconds};
use climon2_plugin_host::{STOP_WITHIN, Standing};
use climon2_plugin_stand_in::{Behaviour, Stop};

const STOP: &str = "{\"jsonrpc\":\"2.0\",\"method\":\"stop\"}\n";

/// An exact plugin exits at `stop`, and is not made to wait: the clock
/// never moves.
#[test]
fn wire_11_an_exact_plugin_stops_at_stop() {
    let scenario = Scenario::installed();
    scenario.stand_in.next(Behaviour::exact().with_child());
    let (mut plugin, run) = scenario.loaded();
    let child = run.wait_for_child();

    plugin.stop(scenario.now);
    assert_eq!(plugin.standing(), Standing::Stopped);
    scenario.finish(&mut plugin);
    run.wait_until_gone();
    child.wait_until_gone();
    assert_eq!(run.heard().last().map(String::as_str), Some(STOP));
}

/// A plugin that ignores `stop` ends when its standard input closes,
/// which the host does straight after.
#[test]
fn wire_11_a_plugin_that_ignores_stop_ends_when_its_input_closes() {
    let scenario = Scenario::installed();
    let behaviour = Behaviour::exact().stop(Stop::AtClose).with_child();
    scenario.stand_in.next(behaviour);
    let (mut plugin, run) = scenario.loaded();
    let child = run.wait_for_child();

    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
    run.wait_until_gone();
    child.wait_until_gone();
    assert_eq!(run.heard().last().map(String::as_str), Some(STOP));
}

/// A plugin that ignores both, and the process it started, are killed as
/// a group at 5 seconds on the test's clock, and not a millisecond before.
#[test]
fn wire_11_a_plugin_that_ignores_both_is_killed_with_its_group_at_five_seconds() {
    let mut scenario = Scenario::installed();
    let behaviour = Behaviour::exact().stop(Stop::Ignores).with_child();
    scenario.stand_in.next(behaviour);
    let (mut plugin, run) = scenario.loaded();
    let child = run.wait_for_child();

    plugin.stop(scenario.now);
    // It has read `stop` and seen its input close, and goes on.
    run.wait_for_closed_input();
    assert_eq!(run.heard().last().map(String::as_str), Some(STOP));

    assert_eq!(STOP_WITHIN, seconds(5));
    scenario.later(STOP_WITHIN - MILLISECOND);
    scenario.turn(&mut plugin);
    assert!(!plugin.finished());
    // Both answer: they run.
    assert_eq!(scenario.stand_in.left_running().len(), 2);

    scenario.later(MILLISECOND);
    scenario.turn(&mut plugin);
    assert!(plugin.finished());
    run.wait_until_gone();
    child.wait_until_gone();
}

/// A kill with no warning ends the plugin and what it started.
#[test]
fn wire_11_a_kill_without_warning_leaves_nothing_behind() {
    let scenario = Scenario::installed();
    let behaviour = Behaviour::exact().stop(Stop::Ignores).with_child();
    scenario.stand_in.next(behaviour);
    let (mut plugin, run) = scenario.loaded();
    let child = run.wait_for_child();

    plugin.kill();
    // The kill is done; the turn after it hands over what is still owed.
    run.wait_until_gone();
    assert!(!plugin.finished());
    scenario.turn(&mut plugin);
    assert!(plugin.finished());
    child.wait_until_gone();
    assert!(scenario.stand_in.left_running().is_empty());
}

/// A plugin that crashed left a process behind. The host kills it when it
/// sees the crash, before any restart.
#[test]
fn wire_11_what_a_crashed_plugin_left_behind_is_killed() {
    let scenario = Scenario::installed();
    scenario.stand_in.next(Behaviour::exact().with_child());
    let (mut plugin, run) = scenario.loaded();
    let child = run.wait_for_child();

    run.crash();
    scenario.until(&mut plugin, "the crash to be seen", |plugin, _| {
        matches!(plugin.standing(), Standing::Restarting(_))
    });
    child.wait_until_gone();
    plugin.stop(scenario.now);
    assert!(plugin.finished());
}
