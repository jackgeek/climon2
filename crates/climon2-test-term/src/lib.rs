//! Real-terminal testing at the process boundary (#21/#31).
//!
//! macOS and Linux share the terminal/session assertions. Process ownership uses
//! macOS kernel process/image ids or Linux procfs pid/start ticks, plus an inherited
//! test-owned descriptor on both. Neither trusts the environment marker alone, or requires
//! an orphan's parent to survive until the next process-table sample.
//!
//! On Windows the same emulated terminal hosts its program in a pseudoconsole that
//! the harness creates directly with the product's pinned ConPTY, configured as a
//! qualified host does (#320, `windows`).

pub mod blanket;
pub mod browser;
pub mod browser_pairing;
pub mod browser_passkey;
pub mod browser_signin;
mod cell;
#[cfg(unix)]
pub mod daemon_clock;
pub mod dialog;
pub mod drawer;
#[cfg(unix)]
mod exit;
mod fixture;
pub mod give_up;
#[cfg(unix)]
mod hello;
pub mod hook_clock;
pub mod impostor;
mod input;
mod inside;
pub mod invitation;
#[cfg(unix)]
mod isolation;
pub mod look;
pub mod model;
mod output;
#[cfg(unix)]
mod ownership;
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub mod ptrace;
pub mod push_service;
pub mod qr;
pub mod refusing;
pub mod release_timing;
#[cfg(unix)]
mod shell;
pub mod shown;
pub mod sign_in;
mod signals;
#[cfg(unix)]
mod temp_home;
mod terminal;
mod test_name;
pub mod web;
#[cfg(windows)]
mod windows;

pub use cell::{AnsiColor, Cell, Color, Cursor, CursorShape, Rendition, Underline, Width};
#[cfg(unix)]
pub use exit::{ChildProcess, exited, exited_polled};
pub use fixture::fixture_args;
#[cfg(unix)]
pub use hello::hello_peer;
pub use input::{Click, Mouse, MouseButton, MouseModifiers};
pub use inside::inside_session;
#[cfg(unix)]
pub use isolation::{Isolation, bin_path, client_library_path, copy_executable, process_command};
pub use output::{output, output_of_run};
#[cfg(unix)]
pub use shell::controlled_bash;
pub use signals::HostSignal;
#[cfg(unix)]
pub use temp_home::{TempHome, runtime_directory, temp_root};
#[cfg(unix)]
pub use terminal::InputTerminal;
#[cfg(unix)]
pub use terminal::harness_shell;
pub use terminal::{Modes, Options, Terminal, Timer, drawn_rows};
pub use test_name::current_test_name;

/// Whether the calling test was run once more where it can start a session,
/// and passed there, so that it returns. On Windows cargo's job lets no
/// session daemon out of it, so the test runs again outside every job. No
/// other system holds a daemon back, and there the test goes on.
#[cfg(unix)]
pub fn rerun_outside() -> bool {
    false
}
#[cfg(windows)]
pub use windows::{
    App, ConPty, Console, Finished, HostModel, HostSettings, Isolation, JobShape, Key,
    LocalAppData, Modifiers, Outside, PWSH_PROMPT, Package, SESSION_PROGRAM, SESSION_VARIABLES,
    SHORT_ROOT, WINDOWS_TIMEOUT, as_account, controlled_pwsh, end_process, held, local_app_data,
    outside_any_session, process_command, process_outside_any_session, pwsh, relay_outside,
    rerun_outside, second_account, session_command, session_home, session_program,
    sweep_local_app_data,
};
