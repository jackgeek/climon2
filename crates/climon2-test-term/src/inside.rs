//! A command started inside a session (#681): the terminal that hosts it is
//! that session's own, with this test in the place of the session's daemon.
use climon2_core::enclosing::{DEPTH_VARIABLE, ID_VARIABLE, TERMINAL_VARIABLE};
use portable_pty::CommandBuilder;
use std::io;

/// Stands for the terminal that will host the command, until it exists.
const ITS_OWN: &str = "its own";

/// Starts `command` inside session `id`, at `depth`, once a
/// [`Terminal`](crate::Terminal) hosts it.
pub fn inside_session(command: &mut CommandBuilder, id: &str, depth: &str) {
    command.env(ID_VARIABLE, id);
    command.env(DEPTH_VARIABLE, depth);
    command.env(TERMINAL_VARIABLE, ITS_OWN);
}

/// Names the terminal with `device`, which is about to host `command`.
pub(crate) fn host(command: &mut CommandBuilder, device: u32) -> io::Result<()> {
    if command.get_env(TERMINAL_VARIABLE) == Some(ITS_OWN.as_ref()) {
        let terminal = climon2_platform::enclosing::terminal(device)?;
        command.env(TERMINAL_VARIABLE, terminal.to_string());
    }
    Ok(())
}
