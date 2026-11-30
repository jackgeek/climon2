//! The hub monitor's link commands on Windows (#549): `c2 monitor pair`
//! asks for the PIN at an echoing console prompt, and a Ctrl+C there ends
//! it as `c2 kill`'s confirmation prompt ends on Windows, with 130.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test that starts the monitor runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_test_term::{HostModel, HostSettings, JobShape, Options, Terminal, rerun_outside};
use portable_pty::CommandBuilder;
use std::time::Duration;
use support::{Home, Package, TIMEOUT, wait};

climon2_test_term::outside_relay!();

/// How long one whole test may take outside every job.
const OUTSIDE: Duration = Duration::from_secs(300);

/// PAIR-09 at the Monitor layer on Windows: a Ctrl+C at the PIN prompt
/// ends `c2 monitor pair` with 130 before anything is dialled, under each
/// host model. The launcher is the console's first program, as a shell's
/// would be, so its own status is the pairing's.
fn a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130(model: HostModel) {
    let (package, home) = (Package::new(), Home::new());
    let mut command = CommandBuilder::new(package.launcher());
    climon2_test_term::outside_any_session(&mut command);
    command.args(["monitor", "pair", "127.0.0.1:9"]);
    command.env("CLIMON2_HOME", home.home());
    command.env("LOCALAPPDATA", home.local());
    let settings = HostSettings {
        model,
        job: JobShape::None,
    };
    let mut terminal =
        Terminal::spawn_hosted(command, 24, 100, Options::default(), settings).unwrap();
    wait(&mut terminal, &home, "PIN: ");
    terminal.send([0x03]).unwrap();
    let status = terminal.wait_exit(TIMEOUT).unwrap();
    assert_eq!(status, 130, "{status:#x}: {}", terminal.screen());
}

#[test]
fn a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130_under_windows_terminal() {
    let name = "a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130_under_windows_terminal";
    if !rerun_outside(name, OUTSIDE) {
        a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130(HostModel::WindowsTerminal);
    }
}

#[test]
fn a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130_under_vs_code() {
    let name = "a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130_under_vs_code";
    if !rerun_outside(name, OUTSIDE) {
        a_ctrl_c_at_the_pin_prompt_ends_the_pairing_with_130(HostModel::VsCode);
    }
}
