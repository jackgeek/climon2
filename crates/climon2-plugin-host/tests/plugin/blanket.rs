//! The blanket checks themselves: a scenario that leaves a process behind,
//! or a secret where it can be read, fails.
use crate::{support::Scenario, system};
use climon2_plugin_stand_in::Behaviour;
use std::{
    fs,
    process::{Command, Stdio},
};

/// A stand-in run by no host: nothing kills what it leaves behind.
fn run_with_no_host(scenario: &Scenario) -> std::process::Child {
    let program = scenario.install(climon2_plugin_stand_in::EVERYTHING);
    system::without_a_window(&mut Command::new(program))
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
#[should_panic(expected = "left running after the scenario")]
fn a_scenario_that_leaves_a_process_behind_fails() {
    let scenario = Scenario::new();
    scenario.stand_in.next(Behaviour::exact().with_child());
    let mut plugin = run_with_no_host(&scenario);
    let run = scenario.stand_in.wait_for_run(1);
    run.wait_for_child();
    run.crash();
    plugin.wait().unwrap();
}

#[test]
fn a_scenario_whose_processes_are_gone_passes() {
    let scenario = Scenario::new();
    scenario.stand_in.next(Behaviour::exact().with_child());
    let mut plugin = run_with_no_host(&scenario);
    let run = scenario.stand_in.wait_for_run(1);
    let child = run.wait_for_child();
    // Its standard input closes, and it takes down what it started.
    drop(plugin.stdin.take());
    plugin.wait().unwrap();
    child.wait_until_gone();
}

#[test]
#[should_panic(expected = "a secret of the scenario is in")]
fn a_scenario_that_leaves_a_secret_in_a_home_file_fails() {
    let mut scenario = Scenario::new();
    scenario.secret("correct horse battery staple");
    let logs = scenario.home().join("logs");
    fs::create_dir(&logs).unwrap();
    fs::write(
        logs.join("host.log"),
        "it said correct horse battery staple",
    )
    .unwrap();
}

/// What a plugin writes to its standard error goes to the host's log, so
/// a secret there is found.
#[test]
#[should_panic(expected = "a secret of the scenario is in a log or a screen")]
fn a_scenario_whose_plugin_logs_a_secret_fails() {
    let mut scenario = Scenario::installed();
    scenario.secret("correct horse battery staple");
    let (mut plugin, run) = scenario.loaded();
    let written = run.complain(b"token: correct horse battery staple\n", 1);
    scenario.until(&mut plugin, "the line to reach the log", |_, events| {
        run.done(written) && !events.is_empty()
    });
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
}
