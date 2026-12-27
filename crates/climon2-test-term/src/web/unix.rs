//! How a test runs a web monitor on macOS and Linux and what it signals it
//! with.
use crate::Terminal;
pub use nix::sys::signal::Signal;
use nix::{sys::signal, unistd::Pid};
use std::{
    os::unix::process::ExitStatusExt as _,
    process::{Command, ExitStatus},
};

/// What Ctrl+C sends.
pub const INTERRUPT: Signal = Signal::SIGINT;

/// What stops a web monitor that a test only wants gone, and the status it
/// then ends with.
pub const STOP: (Signal, i32) = (Signal::SIGTERM, 143);

/// What a user types on an empty line to end a terminal's input: Ctrl+D.
pub const END_OF_INPUT: &[u8] = b"\x04";

/// Nothing more is needed to run one.
pub(super) fn prepared(_command: &mut Command) {}

/// Whether the state file's process `named` is the web monitor that the
/// test started as `child`: the launcher and the CLI become it.
pub(super) fn started(child: u32, named: u32) -> bool {
    named == child
}

/// Sends the process `pid` `signal`.
pub(super) fn send(pid: u32, signal: Signal) {
    let pid = Pid::from_raw(i32::try_from(pid).expect("a process ID"));
    signal::kill(pid, signal).expect("signal the web monitor");
}

/// The process the test started is the web monitor, and is ended as such.
pub(super) fn end(_pid: u32) {}

/// Stops the process `pid` from running until [`thaw`].
pub(super) fn freeze(pid: u32) {
    send(pid, Signal::SIGSTOP);
}

/// Lets the process `pid` go on. One that has ended meanwhile stays so.
pub(super) fn thaw(pid: u32) {
    let pid = Pid::from_raw(i32::try_from(pid).expect("a process ID"));
    let _ = signal::kill(pid, Signal::SIGCONT);
}

pub(super) fn kill(pid: u32) {
    send(pid, Signal::SIGKILL);
}

pub(super) fn was_killed(status: ExitStatus) -> bool {
    status.signal() == Some(Signal::SIGKILL as i32)
}

/// A terminal holds what was written to it once the write returned.
pub(super) fn holds(_terminal: &Terminal, _keys: usize) {}
