//! The macOS smoke test (#1588, #1660): the one end-to-end run that always
//! tests macOS, against the final archive when `CLIMON2_E2E_ARCHIVE` names
//! it. It proves what no unit test of a platform file can: the archive
//! installs, and the launcher, the CLI, the session daemon and the client
//! find each other under a real shell, through a session, a list and an exit
//! status carried back.
//!
//! It runs beside its twin in `packaged.rs` until the macOS switch, when
//! `packaged.rs` becomes Linux-only and this file is macOS's smoke test.

#![cfg(target_os = "macos")]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, controlled_bash, daemon_clock};
use portable_pty::CommandBuilder;
use support::{Package, TIMEOUT, quote, type_until};

/// #21.6/#38: real installer → PATH launcher → CLI → daemon → client, from
/// controlled outer bash to controlled inner bash; a second real PTY lists one
/// session, the command's status reaches the outer shell, then nothing survives.
#[test]
fn installer_built_bash_smoke_lists_one_session_and_preserves_exit_seven() {
    let Some(bash) = controlled_bash() else {
        return;
    };
    let package = Package::new();
    let mut command = unhurried(&package, package.bash(&bash));
    command.env("PS1", "OUTER> ");
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    terminal.wait_for_text("OUTER> ", TIMEOUT).unwrap();
    terminal.wait_for_input_ready(TIMEOUT).unwrap();
    terminal
        .send(format!(
            "PS1='INNER> ' c2 exec {} --noprofile --norc -i; status=$?; printf '\\nOUTER-STATUS=%s\\n' \"$status\"; exit \"$status\"\n",
            quote(&bash)
        ))
        .unwrap();
    terminal.wait_for_text("INNER> ", TIMEOUT).unwrap();
    type_until(&mut terminal, "echo $((6*7))-ok\n", "42-ok");
    let sessions = package.list();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["depth"], 1);
    terminal.send("exit 7\n").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 7);
    terminal.wait_for_text("OUTER-STATUS=7", TIMEOUT).unwrap();
    drop(terminal);
    assert!(package.list().is_empty());
    package.assert_clean();
    package.assert_archive_default_levels();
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
