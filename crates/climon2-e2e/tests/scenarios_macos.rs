//! macOS's platform scenarios (#1588, #1660): whole-product scenarios that
//! only macOS has, run at release and when a change touches macOS's platform
//! files. macOS has one: Apple's own vim and `less` in a session. Those
//! programs, and how they drive a macOS terminal, are facts no climon2
//! source decides, so no unit test of a platform file can hold them.
//!
//! They run beside their twins in `packaged.rs` until the macOS switch, when
//! `packaged.rs` becomes Linux-only and this file is macOS's platform
//! scenarios.

#![cfg(target_os = "macos")]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, daemon_clock};
use portable_pty::CommandBuilder;
use std::fs;
use support::{Package, TIMEOUT, type_until};

/// #16/#21.10/#38: Apple's vim, not the TUI fixture, edits and saves through
/// the installed launcher and returns normally without client screen resets.
#[test]
fn installed_real_vim_edits_and_saves() {
    let package = Package::new();
    let path = package.isolation.home().join("vim.txt");
    fs::write(&path, "vim-original\n").unwrap();
    let mut terminal = launch(
        &package,
        "/usr/bin/vim",
        &["-Nu", "NONE", "-i", "NONE", "-n", path.to_str().unwrap()],
    );
    terminal.wait_for_text("vim-original", TIMEOUT).unwrap();
    type_until(&mut terminal, ":echo 'probe-'.(6*7)\r", "probe-42");
    terminal.send("Govim-through-session\x1b:wq\r").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    drop(terminal);
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "vim-original\nvim-through-session\n"
    );
    package.assert_clean();
}

/// #16/#21.10/#38: Apple's less pages a multi-screen document, responds to
/// resize and navigation, and exits through the actual installed client.
#[test]
fn installed_real_less_navigates_and_resizes() {
    let package = Package::new();
    let path = package.isolation.home().join("less.txt");
    fs::write(
        &path,
        format!("less-top\n{}less-bottom\n", "a document line\n".repeat(90)),
    )
    .unwrap();
    let mut terminal = launch(&package, "/usr/bin/less", &["-R", path.to_str().unwrap()]);
    terminal.wait_for_text("less-top", TIMEOUT).unwrap();
    // `=` shows the file's position until the next key, which less then obeys.
    type_until(&mut terminal, "=", "(press RETURN)");
    terminal.resize(38, 132).unwrap();
    terminal.send("G").unwrap();
    terminal.wait_for_text("less-bottom", TIMEOUT).unwrap();
    terminal.send("q").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    drop(terminal);
    package.assert_clean();
}

/// `command` in which every session daemon's turn clock stands still
/// ([`daemon_clock`]), so a session waits for a client that a loaded machine
/// starts late (#1189). A release archive has no such hook: there the
/// five-second attach window stays real.
fn unhurried(package: &Package, mut command: CommandBuilder) -> CommandBuilder {
    if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_none() {
        let clock = package.isolation.home().join("daemon-clock");
        daemon_clock::stand_still(&clock);
        command.env("CLIMON2_DAEMON_CLOCK", clock);
    }
    command
}

/// `c2 exec program args` on a 30x120 terminal, [`unhurried`].
fn launch(package: &Package, program: &str, args: &[&str]) -> Terminal {
    let mut command = unhurried(package, package.command("c2"));
    command.args(["exec", program]);
    command.args(args);
    Terminal::spawn(command, 30, 120).unwrap()
}
