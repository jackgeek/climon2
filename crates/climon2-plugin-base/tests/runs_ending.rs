//! How a run is ended: by the signal its transport chose, which on Windows
//! is Ctrl+Break whatever it chose, and 3 seconds later on the plugin's clock
//! by a kill.
mod runner;

use climon2_provider_stand_in::{Call, End, Signal};
use runner::{Started, started};
use serde_json::json;
use std::time::Duration;

/// What asks a program to end for each choice, named as [`runner`] does.
const ASKED: [(&str, Signal); 2] = if cfg!(windows) {
    [
        ("interrupt", Signal::CtrlBreak),
        ("terminate", Signal::CtrlBreak),
    ]
} else {
    [
        ("interrupt", Signal::SigInt),
        ("terminate", Signal::SigTerm),
    ]
};

const GRACE: Duration = Duration::from_secs(3);
const MILLISECOND: Duration = Duration::from_millis(1);

/// A program that ignores being asked to end and goes on with its run.
fn stubborn() -> Started {
    let ignored = json!({"then": "goes-on"});
    let signals = json!({"SIGINT": ignored, "SIGTERM": ignored, "CTRL_BREAK": ignored});
    let run = json!([{"wait": "asked"}, {"stdout": "still here\n"}, {"wait": "alive"}]);
    started(run, json!("stays"), signals)
}

/// Shows that the program runs: it goes on with its script.
fn is_alive(call: &Call) {
    call.release("asked");
    call.wait_until_at("alive");
    assert_eq!(call.end(), None);
}

#[test]
fn a_run_is_ended_by_the_signal_chosen_and_nothing_more_is_told_of_it() {
    for (label, signal) in ASKED {
        let name = serde_json::to_value(signal).unwrap();
        let closing = json!({"run": [{"stdout": "closing\n"}], "then": {"exit": 0}});
        let signals = json!({ name.as_str().unwrap(): closing });
        let mut started = started(json!([]), json!("stays"), signals);
        started.run("a", "http", label);
        let call = started.provider.wait_for_call(&[], 1);
        started.release("a");
        assert_eq!(call.wait_for_end(), End::Exited(0));
        assert_eq!(call.signals(), [signal]);
        started.served.next();
        started.served.advance(GRACE);
        assert_eq!(started.served.idle(), [] as [serde_json::Value; 0]);
        started.served.close();
        started.served.over();
    }
}

/// The pair of the 3 seconds, while the plugin goes on.
#[test]
fn a_run_that_ignores_the_signal_is_killed_3_seconds_later() {
    let mut started = stubborn();
    let [(label, signal), _] = ASKED;
    started.run("a", "http", label);
    let call = started.provider.wait_for_call(&[], 1);
    started.release("a");
    call.wait_for_signal(signal);
    started.served.advance(GRACE - MILLISECOND);
    is_alive(&call);
    started.served.advance(MILLISECOND);
    assert_eq!(call.wait_for_end(), End::Killed);
    started.served.close();
    started.served.over();
}

/// The same once the plugin is told to stop, which waits for it.
#[test]
fn a_run_that_ignores_the_signal_at_stop_is_killed_3_seconds_later() {
    let mut started = stubborn();
    let [_, (label, signal)] = ASKED;
    started.run("a", "http", label);
    let call = started.provider.wait_for_call(&[], 1);
    started.served.notify("stop", json!({}));
    call.wait_for_signal(signal);
    started.served.pass(GRACE - MILLISECOND);
    is_alive(&call);
    started.served.pass(MILLISECOND);
    assert_eq!(call.wait_for_end(), End::Killed);
    started.served.over();
}
