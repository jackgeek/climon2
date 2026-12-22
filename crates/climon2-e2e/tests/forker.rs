//! #1748: the children a [`Forker`] forks end with the test process that
//! forked them. A test process killed at a timeout, or with its run
//! cancelled, once left a thousand of them, each holding what it inherited,
//! for hours after its run.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[path = "support/forker.rs"]
mod forker;

use climon2_test_term::give_up::wait_for;
use forker::Forker;
use std::{
    env,
    io::{BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
};

/// Set for the stand-in test process, which then forks until it is killed.
const STAND_IN: &str = "FORKER_STAND_IN";

/// What the stand-in writes once its first child is forked.
const FORKING: &str = "forking";

/// Not a test: the stand-in test process, a copy of this one run with
/// `STAND_IN` set, which forks as a test does and never stops.
#[test]
#[ignore = "the stand-in test process that the test below starts"]
fn stand_in_test_process() {
    if env::var_os(STAND_IN).is_some() {
        let _forker = Forker::start();
        println!("{FORKING}");
        loop {
            thread::park();
        }
    }
}

/// A process the test started, killed when the test ends however it ends.
struct Started(Child);

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn issue1748_a_killed_test_process_takes_its_forked_children_with_it() {
    let mut stand_in = Started(
        Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "stand_in_test_process",
                "--ignored",
                "--nocapture",
            ])
            .env(STAND_IN, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    // Every child the stand-in forks holds its output, as it holds whatever
    // else it inherited: the output ends only once the last of them has.
    let mut output = BufReader::new(stand_in.0.stdout.take().unwrap());
    let mut line = String::new();
    while line.trim() != FORKING {
        line.clear();
        assert_ne!(
            output.read_line(&mut line).unwrap(),
            0,
            "the stand-in ended"
        );
    }
    let (ended, end) = mpsc::channel();
    thread::spawn(move || {
        let _ = output.read_to_end(&mut Vec::new());
        let _ = ended.send(());
    });

    stand_in.0.kill().unwrap();
    stand_in.0.wait().unwrap();

    wait_for("every child the killed stand-in forked to end", || {
        end.try_recv().ok()
    });
}
