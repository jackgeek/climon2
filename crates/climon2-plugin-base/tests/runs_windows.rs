//! What only Windows does with a run (#2443; WPLG-07): each has a job of its
//! own that ends what the program started with it, a program inherits its
//! own streams alone, Ctrl+Break reaches one run alone, and no script is ever
//! run.
#![cfg(windows)]
#[path = "checks/held_windows.rs"]
mod held;
mod runner;

use climon2_provider_stand_in::{Call, End, Script, Signal};
use held::{holds, inheritable};
use runner::{RUNNER, Runner, Started, served::Served, started};
use serde_json::json;
use std::{
    fs, io,
    os::windows::io::{AsRawHandle, RawHandle},
    process::Command,
    time::Duration,
};

const GRACE: Duration = Duration::from_secs(3);
const MILLISECOND: Duration = Duration::from_millis(1);

/// Has a call that begins with `word` start a helper, and then do what
/// `then` says. The helper goes on until it is ended, and both ignore being
/// asked to end.
fn has_a_helper(started: &Started, word: &str, then: &serde_json::Value) {
    let script = |run, then| {
        let source = json!({"by-hand": "a test of the plugin base"});
        let mut script = json!({"program": "ngrok", "source": source, "run": run, "then": then});
        script["signals"] = json!({"CTRL_BREAK": {"then": "goes-on"}});
        Script::parse(&script.to_string()).unwrap()
    };
    let helper = format!("{word}-helper");
    let run = json!([{"starts": helper}, {"wait": "helped"}]);
    started.provider.answer(&[word], script(run, then.clone()));
    let run = json!([{"wait": "alive"}]);
    let stays = json!("stays");
    started.provider.answer(&[&helper], script(run, stays));
}

/// Runs `word` for the relay of that name, which is ended as `stopping`
/// says. Gives the run and its helper.
fn run(started: &mut Started, word: &str, stopping: &str) -> [Call; 2] {
    started.run(word, word, stopping);
    let helper = format!("{word}-helper");
    [word, &helper].map(|word| {
        let call = started.provider.wait_for_call(&[word], 1);
        call.wait_until_at(if word == helper { "alive" } else { "helped" });
        call
    })
}

/// What a program started ends with its run, and with no other's, whether
/// the plugin ends the run, the program ends by itself or the plugin stops.
#[test]
fn what_a_program_started_ends_with_its_own_run() {
    let mut started = started(json!([]), json!("stays"), json!({}));
    for (word, then) in [
        ("ended", json!("stays")),
        ("exits", json!({"exit": 0})),
        ("stopped", json!("stays")),
    ] {
        has_a_helper(&started, word, &then);
    }
    let ended = run(&mut started, "ended", "at once");
    let exits = run(&mut started, "exits", "at once");
    let stopped = run(&mut started, "stopped", "at once");

    started.release("ended");
    for call in ended {
        assert_eq!(call.wait_for_end(), End::Killed);
        assert_eq!(call.signals(), []);
    }
    started.served.next();
    exits[0].release("helped");
    assert_eq!(exits[0].wait_for_end(), End::Exited(0));
    assert_eq!(exits[1].wait_for_end(), End::Killed);
    let end = "Ended { run: Run(2), end: Exited(Some(0)) }";
    assert_eq!(started.told(), end);

    // The others' ends left it alone: it goes on with its run.
    stopped[1].release("alive");
    assert!(stopped.iter().all(|call| call.end().is_none()));
    started.served.notify("stop", json!({}));
    started.served.over();
    for call in stopped {
        assert_eq!(call.wait_for_end(), End::Killed);
    }
}

/// Ctrl+Break reaches the run it is for, with what that started, and neither
/// another run nor the plugin, which is this test's program. One that
/// ignores it is ended with its helper 3 seconds later on the plugin's
/// clock.
#[test]
fn ctrl_break_reaches_one_run_alone_and_what_ignores_it_is_ended() {
    let mut started = started(json!([]), json!("stays"), json!({}));
    for word in ["one", "two"] {
        has_a_helper(&started, word, &json!("stays"));
    }
    let one = run(&mut started, "one", "interrupt");
    let two = run(&mut started, "two", "terminate");
    started.release("one");
    for call in &one {
        call.wait_for_signal(Signal::CtrlBreak);
    }
    started.served.next();
    started.served.advance(GRACE - MILLISECOND);
    // It goes on with its run.
    assert!(one.iter().all(|call| call.end().is_none()));
    started.served.advance(MILLISECOND);
    for call in &one {
        assert_eq!(call.wait_for_end(), End::Killed);
        assert_eq!(call.signals(), [Signal::CtrlBreak]);
    }
    for call in &two {
        assert_eq!(call.end(), None);
        assert_eq!(call.signals(), []);
    }
    started.served.notify("stop", json!({}));
    for call in &two {
        call.wait_for_signal(Signal::CtrlBreak);
    }
    started.served.pass(GRACE);
    started.served.over();
    for call in &two {
        assert_eq!(call.wait_for_end(), End::Killed);
    }
}

/// A plugin's own standard streams are handles that a program it starts
/// could inherit, as its host made them. Here this test is the plugin, with
/// three such pipes.
#[test]
fn a_program_and_what_it_starts_hold_nothing_of_the_plugins() {
    let pipes = [(); 3].map(|()| io::pipe().unwrap());
    let own: Vec<RawHandle> = pipes.iter().map(|(end, _)| end.as_raw_handle()).collect();
    own.iter().copied().for_each(inheritable);
    let mut started = started(json!([]), json!("stays"), json!({}));
    has_a_helper(&started, "one", &json!("stays"));
    let calls = run(&mut started, "one", "at once");
    // The control: a program started in the usual way has them.
    let mut usual = Command::new(started.provider.path()).spawn().unwrap();
    started.provider.wait_for_call(&[], 3);
    for handle in own {
        assert!(holds(usual.id(), handle));
        assert!(calls.iter().all(|call| !holds(call.pid(), handle)));
    }
    usual.kill().unwrap();
    usual.wait().unwrap();
    started.served.close();
    started.served.over();
}

/// Even named by its full path, a script is not run.
#[test]
fn a_script_is_told_as_a_program_that_cannot_be_started() {
    let folder = tempfile::tempdir().unwrap();
    let made = folder.path().join("made");
    for extension in ["cmd", "bat", "com", "ps1"] {
        let script = folder.path().join(format!("ngrok.{extension}"));
        fs::write(&script, format!("echo made> \"{}\"\r\n", made.display())).unwrap();
        let mut served = Served::hub::<Runner>(&RUNNER, json!({"program": script}));
        served.ask(
            "resolve",
            json!({"relay": "a", "address": "http", "label": ""}),
        );
        let told = served.next();
        let ended = "Ended { run: Run(1), end: NotStarted }";
        assert_eq!(told["params"]["message"], ended, "{extension}");
        served.close();
        served.over();
    }
    assert!(!made.exists());
}
