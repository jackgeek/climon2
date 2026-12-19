//! #1325 (spec #1300): until #1433 the web monitor's executable only says,
//! on Windows, that the web monitor is not yet available there, whatever
//! it is given.
#![cfg(windows)]

use std::process::Command;

#[test]
fn the_web_monitor_says_only_that_it_is_not_yet_available_on_windows() {
    for args in [&[][..], &["--force"], &["--nope"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_climon2-web"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(125), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "climon2: error: the web monitor is not yet available on Windows\n",
            "{args:?}"
        );
    }
}
