//! The daemon binary's answer to an invalid invocation, in its own words
//! (#317, #1626). It has no platform condition: the same line and status
//! on every platform.
use std::process::Command;

/// An invocation the daemon cannot read is its own failure: status 125,
/// nothing on stdout, and exactly the one line on stderr.
#[test]
fn an_invalid_invocation_is_the_daemons_own_failure_in_its_own_words() {
    for arguments in [&["--session-id"][..], &[], &["--unknown", "value"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_climon2-daemon"))
            .args(arguments)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(125), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "climon2: error: invalid daemon invocation\n",
            "{arguments:?}"
        );
    }
}
