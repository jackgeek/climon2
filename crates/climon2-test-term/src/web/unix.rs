//! How a test runs a web monitor on macOS and Linux and what it signals it
//! with.
pub use nix::sys::signal::Signal;
use nix::{sys::signal, unistd::Pid};
use std::process::Command;

/// What Ctrl+C sends.
pub const INTERRUPT: Signal = Signal::SIGINT;

/// What stops a web monitor that a test only wants gone, and the status it
/// then ends with.
pub const STOP: (Signal, i32) = (Signal::SIGTERM, 143);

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
