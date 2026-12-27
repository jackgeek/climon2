//! The Windows host (#320): the harness creates the pseudoconsole itself with
//! the product's pinned ConPTY and configures it as a qualified host does
//! (docs/for-humans/windows/qualification.md, "Host models"). portable-pty cannot,
//! because it fixes the creation flags and only ends a process abruptly.
//!
//! This is test code: it must pass its own tests in the Windows Test job and
//! is outside CRAP and mutation (docs/for-humans/windows/quality.md).

mod account;
mod apps;
mod conpty;
pub mod held;
mod host;
mod host_timing;
mod isolation;
mod job;
mod keys;
mod local_app_data;
mod outside;
mod package;
mod program;
mod pwsh;
mod session;

pub use account::{as_account, second_account};
pub use apps::App;
pub use conpty::ConPty;
pub use host::{HostModel, HostSettings, Terminal};
pub use isolation::{Isolation, process_command};
pub use job::JobShape;
pub use keys::{Key, Modifiers};
pub use local_app_data::{
    LocalAppData, SHORT_ROOT, end_process, local_app_data, sweep_local_app_data,
};
pub use outside::{Finished, Outside, relay_outside, rerun_outside};
pub use package::Package;
pub use program::{Console, SESSION_PROGRAM, session_command, session_home, session_program};
pub use pwsh::{PWSH_PROMPT, controlled_pwsh, pwsh};
pub use session::{SESSION_VARIABLES, outside_any_session, process_outside_any_session};

/// Windows' own `timeout`, by its full path, for a command line typed into
/// `cmd`, which expands `%SystemRoot%`. By bare name a `PATH` from Git Bash,
/// as on the own Windows runner, finds GNU `timeout` first, which refuses
/// `/t` and ends at once (#1804).
pub const WINDOWS_TIMEOUT: &str = r"%SystemRoot%\System32\timeout.exe";
