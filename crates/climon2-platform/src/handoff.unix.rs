//! The hand-off on Unix: `exec` puts the program in this process's place,
//! under the same process ID. A terminal's signals reach whichever program
//! runs there, so there is nothing to wait through.
use std::{io, os::unix::process::CommandExt, process::Command};

/// Replaces this process with `command`'s program. Returns only the reason
/// it could not.
pub(super) fn replace(mut command: Command) -> io::Error {
    command.exec()
}

pub(super) fn wait_through_console_events() -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    /// There is no console event to wait through, so it always succeeds.
    #[test]
    fn waiting_through_console_events_succeeds() {
        super::super::wait_through_console_events().unwrap();
    }
}
