#![cfg(any(target_os = "macos", target_os = "linux"))]

use climon2_test_term::{exited, exited_polled};
use nix::{errno::Errno, sys::signal, unistd::Pid};
use std::process::Command;

/// Whether `pid` is gone: neither running nor a zombie waiting to be reaped.
fn reaped(pid: u32) -> bool {
    signal::kill(Pid::from_raw(pid as i32), None) == Err(Errno::ESRCH)
}

/// A child that exits is reaped with its own status.
#[test]
fn a_child_that_exits_is_reaped_with_its_own_status() {
    let child = Command::new("/bin/sh")
        .args(["-c", "exit 7"])
        .spawn()
        .unwrap();
    let pid = child.id();
    let status = exited(child);
    assert_eq!(status.and_then(|status| status.code()), Some(7));
    assert!(reaped(pid));
}

/// A child still running when the wait gives up is killed and reaped, so a
/// wedged child fails its test instead of hanging it or outliving it. A
/// session daemon is known only by its PID. The wait here gives up after
/// its first look, as give-up code does after minutes.
#[test]
fn a_child_still_running_when_the_wait_gives_up_is_killed_and_reaped() {
    let child = Command::new("/bin/sleep").arg("60").spawn().unwrap();
    let pid = child.id();
    // Released so that only its PID identifies it, like a daemon's.
    drop(child);
    let looked = exited_polled(pid, |poll| {
        assert_eq!(poll(), None, "sleep 60 exited at once");
        None
    });
    assert_eq!(looked, None);
    assert!(reaped(pid));
}

/// A terminal's hosted program is waited for until it exits, and its own code is given.
#[test]
fn a_terminal_gives_its_programs_own_exit_code() {
    let mut command = portable_pty::CommandBuilder::new("/bin/sh");
    command.args(["-c", "exit 7"]);
    let mut terminal = climon2_test_term::Terminal::spawn(command, 24, 80).unwrap();
    assert_eq!(terminal.exit_code(), 7);
}
