//! Whether, and how, a session's command can be started as typed (#322;
//! docs/for-humans/windows/lifecycle.md, "Command resolution and
//! arguments").
//!
//! On Windows climon2 finds the command itself, and a batch file's arguments
//! pass through `cmd.exe`, which cannot carry every argument unchanged
//! (`command.windows.rs`). On Unix the system's exec finds the command and
//! gets each argument as a NUL-terminated string, so climon2 resolves
//! nothing and refuses only what no exec can carry, a NUL, which no Unix
//! process can be given in its own arguments (`command.unix.rs`).
use std::{
    ffi::{OsStr, OsString},
    path::Path,
};

/// Why a command cannot be launched.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// Windows only: no `PATH` folder, or the working directory for a
    /// command naming a folder, holds it. On Unix the exec reports it.
    NotFound,
    /// The command or an argument cannot reach the program unchanged: on
    /// Windows, an argument of a batch file holding CR, LF or NUL; on Unix,
    /// any string holding NUL.
    Unrepresentable,
}

/// What the system's start call is given for a command. On Windows, the
/// program `CreateProcessW` runs and the command line it passes; on Unix,
/// nothing beyond the command as typed.
pub struct Launch(os::Launch);

impl Launch {
    /// The platform's own form, for the PTY seam that starts it.
    #[allow(dead_code, reason = "only the Windows PTY reads it")]
    pub(crate) fn native(&self) -> &os::Launch {
        &self.0
    }
}

/// How to start `command` with `arguments`. On Windows it is resolved with
/// this process's `PATH` and `PATHEXT` and, for a command naming a folder,
/// from `cwd`; on Unix it is never [`Refusal::NotFound`].
pub fn launch(command: &OsStr, arguments: &[OsString], cwd: &Path) -> Result<Launch, Refusal> {
    os::launch(command, arguments, cwd).map(Launch)
}

/// Whether `command` can be given `arguments` unchanged: false only for
/// [`Refusal::Unrepresentable`]. A command that is not found passes, since
/// the daemon reports it. Every command a Unix process is given passes.
pub fn representable(command: &OsStr, arguments: &[OsString], cwd: &Path) -> bool {
    launch(command, arguments, cwd).err() != Some(Refusal::Unrepresentable)
}

#[cfg(unix)]
#[path = "command.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "command.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
