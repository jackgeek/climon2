//! How the stand-in takes a signal, and what the record says of it.
#![cfg(unix)]

mod support;

use climon2_provider_stand_in::{End, Signal};
use nix::{sys::signal, unistd::Pid};
use std::{
    io::{BufReader, Read},
    os::unix::process::ExitStatusExt,
    process::{Child, ChildStdout},
};
use support::{line, script, start, tailscale};

const ALL: [(Signal, signal::Signal); 3] = [
    (Signal::SigHup, signal::SIGHUP),
    (Signal::SigInt, signal::SIGINT),
    (Signal::SigTerm, signal::SIGTERM),
];

fn send(child: &Child, signal: signal::Signal) {
    let id = Pid::from_raw(child.id().try_into().unwrap());
    signal::kill(id, signal).unwrap();
}

fn rest(stdout: &mut BufReader<ChildStdout>) -> String {
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    rest
}

#[test]
fn a_signal_the_script_does_not_name_ends_the_program() {
    let (_folder, provider) = tailscale();
    provider.answer(
        &[],
        script(r#""run": [{ "wait": "never" }], "then": "stays""#),
    );
    for (nth, (signal, native)) in (1..).zip(ALL) {
        let (mut child, _stdout) = start(provider.path(), &[]);
        let call = provider.wait_for_call(&[], nth);
        send(&child, native);
        assert_eq!(child.wait().unwrap().signal(), Some(native as i32));
        assert_eq!(call.signals(), [signal]);
        assert_eq!(call.end(), Some(End::Signalled(signal)));
    }
}

#[test]
fn a_signal_can_make_the_program_write_and_exit() {
    let (_folder, provider) = tailscale();
    let run = r#""run": [{ "stdout": "up\n" }], "then": "stays", "signals": {
        "SIGINT": { "run": [{ "stdout": "closing\n" }, { "wait": "closed" }], "then": { "exit": 7 } }
    }"#;
    provider.answer(&[], script(run));
    let (mut child, mut stdout) = start(provider.path(), &[]);
    let call = provider.wait_for_call(&[], 1);
    assert_eq!(line(&mut stdout), "up\n");
    send(&child, signal::SIGINT);
    call.wait_until_at("closed");
    // One that comes while it closes is recorded and changes nothing.
    send(&child, signal::SIGTERM);
    call.wait_for_signal(Signal::SigTerm);
    call.release("closed");
    assert_eq!(rest(&mut stdout), "closing\n");
    assert_eq!(child.wait().unwrap().code(), Some(7));
    assert_eq!(call.signals(), [Signal::SigInt, Signal::SigTerm]);
    assert_eq!(call.end(), Some(End::Exited(7)));
}

#[test]
fn a_program_that_ignores_a_signal_plays_on_until_it_is_killed() {
    let (_folder, provider) = tailscale();
    let run = r#""run": [{ "wait": "more" }, { "stdout": "still up\n" }], "then": "stays",
        "signals": { "SIGTERM": { "then": "goes-on" } }"#;
    provider.answer(&[], script(run));
    let (mut child, mut stdout) = start(provider.path(), &[]);
    let call = provider.wait_for_call(&[], 1);
    send(&child, signal::SIGTERM);
    call.wait_for_signal(Signal::SigTerm);
    call.release("more");
    assert_eq!(line(&mut stdout), "still up\n");
    assert_eq!(call.end(), None);
    child.kill().unwrap();
    assert_eq!(child.wait().unwrap().signal(), Some(signal::SIGKILL as i32));
    assert_eq!(call.wait_for_end(), End::Killed);
    assert_eq!(call.signals(), [Signal::SigTerm]);
}
