//! #1256: raising this process's soft descriptor limit and putting it back.
//! Every limit is read by a program the raising process starts, as its
//! `ulimit` says, and the raising process is a child of the test, whose own
//! limit never changes.
#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_platform::descriptor_limit;
use std::process::Command;

/// The soft and the hard limit a program started now has.
fn inherited() -> String {
    let output = Command::new("/bin/sh")
        .args(["-c", "echo $(ulimit -Sn) $(ulimit -Hn)"])
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Raises the limit to each of `CLIMON2_NEEDED`, then restores it, and
/// prints what a program started before, between and after inherits.
#[test]
#[ignore = "owned subprocess fixture"]
fn raising_fixture() {
    println!("\ninherited {}", inherited());
    for needed in std::env::var("CLIMON2_NEEDED").unwrap().split(' ') {
        descriptor_limit::raise(needed.parse().unwrap());
        println!("inherited {}", inherited());
    }
    descriptor_limit::restore().unwrap();
    println!("inherited {}", inherited());
}

/// What each program the fixture starts inherits, with the limits `soft`
/// and `hard` at first, as it raises its limit to each of `needed`.
fn raising(soft: u64, hard: u64, needed: &str) -> Vec<String> {
    let output = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!(
            r#"ulimit -Sn {soft} && ulimit -Hn {hard} && exec "$0" "$@""#
        ))
        .arg(std::env::current_exe().unwrap())
        .args(fixture::fixture_args("raising_fixture"))
        .env("CLIMON2_NEEDED", needed)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success(), "{text}");
    text.lines()
        .filter_map(|line| line.strip_prefix("inherited "))
        .map(str::to_owned)
        .collect()
}

/// The limit rises only as far as needed, and the hard limit stays. A
/// program started after the restore has the limit the process first had,
/// however often it was raised.
#[test]
fn issue1256_a_raised_limit_is_put_back_for_the_next_program() {
    assert_eq!(
        raising(100, 600, "300 400"),
        ["100 600", "300 600", "400 600", "100 600"]
    );
}

/// With a hard limit below what is needed, the soft limit rises as far as
/// it allows.
#[test]
fn issue1256_the_hard_limit_bounds_a_raise() {
    assert_eq!(raising(100, 200, "300"), ["100 200", "200 200", "100 200"]);
}

/// A limit that is high enough is neither lowered nor changed by a restore.
#[test]
fn issue1256_a_limit_high_enough_stays() {
    assert_eq!(raising(500, 600, "300"), ["500 600", "500 600", "500 600"]);
}
