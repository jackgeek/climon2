//! #1592: a libtest fixture started with [`fixture_args`] can live as long
//! as it likes without libtest printing into its output.
//!
//! libtest's main thread prints "test <name> has been running for over 60
//! seconds" only when its wait for a running test reaches a deadline it set
//! 60 s after the test began. Its main thread is the one writer while the
//! test runs, so a wait with no deadline means nothing wakes it to print,
//! however long the fixture lives. The tests look at that wait itself, the
//! system call the main thread is blocked in, so no real time has to pass.
//! Linux only: `/proc/<pid>/syscall` shows a blocked thread's call.
#![cfg(target_os = "linux")]

use climon2_test_term::{fixture_args, give_up};
use nix::libc;
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    process::{Child, ChildStdout, Command, Stdio},
};

/// The fixture: says it is held, then holds until its input ends.
#[test]
#[ignore = "run as a fixture by the tests below"]
fn held_fixture() {
    println!("held");
    std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
    println!("released");
}

/// A held fixture, started with `arguments`, and its output after `held`.
struct Held {
    child: Child,
    stdout: BufReader<ChildStdout>,
    output: String,
}

impl Held {
    fn start(arguments: &[&str]) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut output = String::new();
        while !output.ends_with("held\n") {
            assert_ne!(stdout.read_line(&mut output).unwrap(), 0, "{output}");
        }
        Self {
            child,
            stdout,
            output,
        }
    }

    /// The timeout argument of the futex wait libtest's main thread is
    /// blocked in, as `/proc` shows it: `0x0` for a wait with no deadline.
    fn libtest_wait(&self) -> String {
        let calls = format!("/proc/{}/syscall", self.child.id());
        give_up::wait_for("libtest's main thread to wait for the test", || {
            let call = fs::read_to_string(&calls).unwrap();
            let mut fields = call.split_whitespace();
            // A running thread shows `running`, which is no number.
            let number: libc::c_long = fields.next()?.parse().ok()?;
            // The futex's address, operation and value come before it.
            (number == libc::SYS_futex).then(|| fields.nth(3).unwrap().to_owned())
        })
    }

    /// Ends the fixture's input and returns all it wrote.
    fn release(mut self) -> String {
        drop(self.child.stdin.take());
        self.stdout.read_to_string(&mut self.output).unwrap();
        assert!(self.child.wait().unwrap().success(), "{}", self.output);
        self.output
    }
}

/// With [`fixture_args`], libtest waits for the fixture with no deadline,
/// so it never prints the warning, and the fixture's output is its own
/// between libtest's `running 1 test` and its result: quiet, libtest names
/// no test.
#[test]
fn libtest_waits_for_a_fixture_with_no_deadline() {
    let held = Held::start(&fixture_args("held_fixture"));
    assert_eq!(held.libtest_wait(), "0x0");
    let output = held.release();
    let (before, _) = output
        .split_once("test result: ok. 1 passed;")
        .unwrap_or_else(|| panic!("{output}"));
    assert_eq!(before, "\nrunning 1 test\nheld\nreleased\n.\n");
}

/// The control: one more test thread, and libtest waits for the same
/// fixture with a deadline, the one that prints the warning after 60 s.
/// The wait above is no accident of when it was looked at.
#[test]
fn with_two_test_threads_libtest_waits_for_a_fixture_with_a_deadline() {
    let held = Held::start(&[
        "--exact",
        "held_fixture",
        "--include-ignored",
        "--nocapture",
        "--test-threads=2",
        "--quiet",
    ]);
    assert_ne!(held.libtest_wait(), "0x0");
    held.release();
}
