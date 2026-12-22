//! #1256: macOS refuses a soft descriptor limit above
//! `kern.maxfilesperproc`, though the hard limit reads as unlimited, so a
//! raise stops there. The raising process is a child of the test, whose
//! own limit never changes, and reports what a program it starts inherits.
#![cfg(target_os = "macos")]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_platform::descriptor_limit;
use std::process::Command;

/// What `/bin/sh -c script` prints, trimmed.
fn shell(script: &str) -> String {
    let output = Command::new("/bin/sh")
        .args(["-c", script])
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Raises the limit to `CLIMON2_NEEDED` and prints the soft limit a
/// program started then inherits.
#[test]
#[ignore = "owned subprocess fixture"]
fn raising_fixture() {
    descriptor_limit::raise(std::env::var("CLIMON2_NEEDED").unwrap().parse().unwrap());
    println!("\ninherited {}", shell("ulimit -Sn"));
}

/// With the hard limit above `kern.maxfilesperproc` and more needed than
/// that, the soft limit rises to `kern.maxfilesperproc` and no further.
#[test]
fn issue1256_the_kernel_bounds_a_raise() {
    let most: u64 = shell("/usr/sbin/sysctl -n kern.maxfilesperproc")
        .parse()
        .unwrap();
    let hard = shell("ulimit -Hn");
    assert!(
        hard == "unlimited" || hard.parse::<u64>().unwrap() > most,
        "the hard limit {hard} must be above kern.maxfilesperproc {most}"
    );
    let output = Command::new("/bin/sh")
        .args(["-c", r#"ulimit -Sn 256 && exec "$0" "$@""#])
        .arg(std::env::current_exe().unwrap())
        .args(fixture::fixture_args("raising_fixture"))
        .env("CLIMON2_NEEDED", (most + 1000).to_string())
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success(), "{text}");
    let inherited = text
        .lines()
        .find_map(|line| line.strip_prefix("inherited "));
    assert_eq!(inherited, Some(most.to_string().as_str()), "{text}");
}
