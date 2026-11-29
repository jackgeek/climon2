//! #501 (spec #488): monitor links are specified for macOS and Linux only,
//! so on Windows the monitor executable refuses to pair and to forget.
#![cfg(windows)]

use std::process::Command;

#[test]
fn the_monitor_refuses_to_pair_on_windows() {
    let output = Command::new(env!("CARGO_BIN_EXE_climon2-monitor"))
        .args(["pair", "127.0.0.1:7222"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(125));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "climon2: error: c2 monitor pair runs on macOS and Linux only\n"
    );
}

#[test]
fn the_monitor_refuses_to_forget_on_windows() {
    let output = Command::new(env!("CARGO_BIN_EXE_climon2-monitor"))
        .args(["forget", "buildbox"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(125));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "climon2: error: c2 monitor forget runs on macOS and Linux only\n"
    );
}

/// #513: `list`, `edit`, `disconnect` and `reconnect` refuse as `pair` and
/// `forget` do.
#[test]
fn the_monitor_refuses_every_link_command_on_windows() {
    for (args, verb) in [
        (&["list"][..], "list"),
        (&["list", "--json"], "list"),
        (&["edit", "buildbox", "--name", "yak"], "edit"),
        (&["disconnect", "buildbox"], "disconnect"),
        (&["reconnect", "buildbox"], "reconnect"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_climon2-monitor"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(125), "{args:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("climon2: error: c2 monitor {verb} runs on macOS and Linux only\n")
        );
    }
}
