//! A test's commands start outside any climon2 session (#437). A test run
//! from inside one inherits the variables that name it, and `c2 exec` would
//! then warn that it starts nested and wait at the prompt for Enter. A slow
//! machine must not fail the session they start either, so the session gets
//! the give-up limits ([`give_up::session_limits`], #1226, #1247).

use crate::give_up;
use climon2_core::enclosing::{
    DEPTH_VARIABLE, ID_VARIABLE, INHERITED_DEPTH_VARIABLE, TERMINAL_VARIABLE,
};
use portable_pty::CommandBuilder;
use std::process::Command;

/// The variables a session's command inherits about it.
pub const SESSION_VARIABLES: [&str; 4] = [
    ID_VARIABLE,
    DEPTH_VARIABLE,
    TERMINAL_VARIABLE,
    INHERITED_DEPTH_VARIABLE,
];

/// The log filter a session's command inherits. Tests wait for debug-level
/// log lines such as "client attached", so a filter inherited from the
/// session the tests run in must not reach the commands they start.
pub const LOG_VARIABLE: &str = "CLIMON2_LOG";

/// Removes [`SESSION_VARIABLES`] and [`LOG_VARIABLE`] from what `command`
/// inherits, and gives a session it starts the give-up limits.
/// A test that means to start nested sets them again afterwards.
pub fn outside_any_session(command: &mut CommandBuilder) {
    for name in SESSION_VARIABLES.into_iter().chain([LOG_VARIABLE]) {
        command.env_remove(name);
    }
    for (name, limit) in give_up::session_limits() {
        command.env(name, limit);
    }
}

/// [`outside_any_session`] for a process run without a terminal, which
/// gets a console of its own that no one sees, as a script run in a
/// terminal has one. A test run with no console would otherwise give each
/// console program it starts a new one, and creating it sometimes held the
/// program back 13 to 15 seconds before it ran (LOSS-08's address edit by
/// command; #388 saw the same in `climon2-measure`). A test run again
/// outside every job ([`rerun_outside`](super::rerun_outside)) has a hidden
/// console of its own since the relay starts it with one.
pub fn process_outside_any_session(command: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    for name in SESSION_VARIABLES.into_iter().chain([LOG_VARIABLE]) {
        command.env_remove(name);
    }
    command.envs(give_up::session_limits());
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn a_command_outside_any_session_names_none() {
        let mut command = CommandBuilder::new("c2");
        command.env("CLIMON2_SESSION_ID", "outer");
        command.env("climon2_session_depth", "1");
        command.env("CLIMON2_LOG", "info");
        command.env("CLIMON2_HOME", "home");
        outside_any_session(&mut command);
        assert_eq!(command.get_env("CLIMON2_SESSION_ID"), None);
        assert_eq!(command.get_env("CLIMON2_SESSION_DEPTH"), None);
        assert_eq!(command.get_env("CLIMON2_LOG"), None);
        assert_eq!(command.get_env("CLIMON2_HOME"), Some("home".as_ref()));
        for (name, limit) in give_up::session_limits() {
            assert_eq!(command.get_env(name), Some(limit.as_ref()));
        }
    }

    #[test]
    fn a_process_outside_any_session_names_none() {
        let mut command = Command::new("c2");
        command.env("CLIMON2_SESSION_ID", "outer");
        command.env("CLIMON2_LOG", "info");
        command.env("CLIMON2_HOME", "home");
        process_outside_any_session(&mut command);
        let [(startup, limit), (attach, attach_limit)] = give_up::session_limits();
        let envs: Vec<_> = command.get_envs().collect();
        assert_eq!(
            envs,
            [
                (OsStr::new(attach), Some(OsStr::new(&attach_limit))),
                (OsStr::new(startup), Some(OsStr::new(&limit))),
                (OsStr::new("CLIMON2_HOME"), Some(OsStr::new("home"))),
                (OsStr::new("CLIMON2_LOG"), None),
                (OsStr::new("CLIMON2_SESSION_DEPTH"), None),
                (OsStr::new("CLIMON2_SESSION_ID"), None),
                (OsStr::new("CLIMON2_SESSION_INHERITED_DEPTH"), None),
                (OsStr::new("CLIMON2_SESSION_TERMINAL"), None),
            ]
        );
    }
}
