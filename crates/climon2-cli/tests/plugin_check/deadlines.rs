//! KIT-03: each time the default run checks, as a pair on a clock the test
//! moves: a plugin that answers a millisecond before the bound passes, and
//! one that has not answered at it fails.
use crate::{
    defects::heard,
    support::{Setup, exact, failures},
};
use climon2_cli::plugin::check::Check;
use climon2_plugin_stand_in::{Behaviour, ByHand, Defect, Hello, Run, Start};
use serde_json::{Value, json};
use std::time::Duration;

const MILLISECOND: Duration = Duration::from_millis(1);

/// How many turns the checker takes a millisecond before the bound.
const TURNS: usize = 3;

/// A plugin that is late once, in the run `late` says of.
struct Late {
    check: Check,
    within: Duration,
    install: fn(&Setup),
    late: fn(&Run) -> bool,
    /// Does what it is late with.
    at_last: fn(&Run),
}

/// Makes the checks of the plugin that is `late`, which does what it owes
/// a millisecond before the bound, or never.
fn failed(late: &Late, in_time: bool) -> Vec<Check> {
    let setup = Setup::installed();
    (late.install)(&setup);
    let start = Duration::from_secs(1000);
    let mut turns = 0;
    let findings = setup.check_on(&mut || {
        if turns == 0 && !setup.stand_in.runs().last().is_some_and(late.late) {
            return start;
        }
        turns += 1;
        if turns <= TURNS {
            return start + late.within - MILLISECOND;
        }
        if !in_time {
            return start + late.within;
        }
        if turns == TURNS + 1 {
            (late.at_last)(setup.stand_in.runs().last().unwrap());
        }
        start + late.within - MILLISECOND
    });
    assert!(turns > TURNS, "{findings}");
    failures(&findings)
}

fn pair(late: &Late) {
    assert_eq!(failed(late, true), []);
    assert_eq!(failed(late, false), [late.check]);
}

/// The reply to `hello` that an exact stand-in gives.
fn reply(run: &Run) {
    let result = json!({"version": 1, "name": "foo", "web": true, "link": ["hub", "relay"]});
    run.send(&json!({"jsonrpc": "2.0", "id": 1, "result": result}));
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_03_a_reply_to_hello_has_ten_seconds() {
    pair(&Late {
        check: Check::HelloTime,
        within: Duration::from_secs(10),
        install: |setup| setup.stand_in.next(exact().hello(Hello::Silent)),
        late: |run| heard(run, "hello") && run.started().arguments == ["serve"],
        at_last: reply,
    });
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_03_an_answer_to_start_has_ten_seconds() {
    pair(&Late {
        check: Check::StartTime,
        within: Duration::from_secs(10),
        install: |setup| {
            let silent = Behaviour::exact().start(Start::Silent);
            setup.stand_in.always(silent);
        },
        late: |run| heard(run, "start"),
        at_last: |run| {
            let start: Value = run.wait_for_message("start");
            let options = start["params"]["options"].as_object().unwrap();
            let option = options.keys().next().unwrap();
            let error = json!({"code": -32000, "message": option, "data": {"code": "bad-options"}});
            run.send(&json!({"jsonrpc": "2.0", "id": start["id"], "error": error}));
        },
    });
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_03_an_exit_after_stop_has_five_seconds() {
    pair(&Late {
        check: Check::Stop,
        within: Duration::from_secs(5),
        install: |setup| setup.stand_in.next(exact().with(Defect::HangsAtStop)),
        late: |run| heard(run, "stop"),
        at_last: Run::crash,
    });
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_03_an_exit_at_a_closed_stdin_has_five_seconds() {
    pair(&Late {
        check: Check::ClosedInput,
        within: Duration::from_secs(5),
        install: |setup| {
            let behaviour = exact().with(Defect::OutlivesItsInput);
            setup.stand_in.always(behaviour);
        },
        late: |run| run.input_closed() && !heard(run, "stop"),
        at_last: Run::crash,
    });
}

#[test]
#[cfg_attr(windows, ignore = "no plugin starts on Windows yet (#2441)")]
fn kit_03_a_plugin_run_by_hand_has_ten_seconds() {
    pair(&Late {
        check: Check::ByHand,
        within: Duration::from_secs(10),
        install: |setup| setup.stand_in.by_hand(ByHand::Stays),
        late: |run| run.started().arguments.is_empty(),
        at_last: Run::crash,
    });
}
