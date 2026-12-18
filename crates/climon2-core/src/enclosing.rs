//! The session a process runs inside (#681): the one its environment names,
//! when its terminal is that session's own.
//!
//! Every program started from a session inherits the session's variables, a
//! terminal emulator or an editor included, and hands them on to terminals
//! that aren't the session's. So the daemon also names the terminal it made,
//! and `climon2-platform`'s `enclosing` checks it.
use crate::{ContractError, SessionId};
use std::{
    ffi::{OsStr, OsString},
    fmt,
    num::NonZeroU32,
    str::FromStr,
};

pub const ID_VARIABLE: &str = "CLIMON2_SESSION_ID";
pub const DEPTH_VARIABLE: &str = "CLIMON2_SESSION_DEPTH";
/// The daemon's [`SessionTerminal`].
pub const TERMINAL_VARIABLE: &str = "CLIMON2_SESSION_TERMINAL";
/// What [`inherited_depth`] counts.
pub const INHERITED_DEPTH_VARIABLE: &str = "CLIMON2_SESSION_INHERITED_DEPTH";

/// A session's own terminal, as its daemon names it for the command:
/// `<daemon PID>:<daemon start>:<device>`. The daemon keeps the terminal for
/// as long as it runs, so while that very process lives, nothing else can
/// have the same terminal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionTerminal {
    pub daemon_pid: u32,
    /// When the daemon started, in the unit its platform tells processes
    /// apart by.
    pub daemon_started: u64,
    /// The terminal's device number; 0 on Windows, whose consoles have none.
    pub device: u32,
}

impl fmt::Display for SessionTerminal {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            daemon_pid,
            daemon_started,
            device,
        } = self;
        write!(out, "{daemon_pid}:{daemon_started}:{device}")
    }
}

impl FromStr for SessionTerminal {
    type Err = ContractError;

    fn from_str(text: &str) -> Result<Self, ContractError> {
        fields(text).ok_or_else(|| ContractError("invalid session terminal".into()))
    }
}

fn fields(text: &str) -> Option<SessionTerminal> {
    let [pid, started, device] = text.split(':').collect::<Vec<_>>().try_into().ok()?;
    Some(SessionTerminal {
        daemon_pid: pid.parse().ok()?,
        daemon_started: started.parse().ok()?,
        device: device.parse().ok()?,
    })
}

/// The session a process runs inside.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Enclosing {
    pub id: SessionId,
    pub depth: NonZeroU32,
}

impl Enclosing {
    /// The session `environment` names, if `is_own` finds the terminal it
    /// names to be this process's own. A depth that is missing or malformed
    /// is 1.
    pub fn read(
        environment: &[(OsString, OsString)],
        is_own: impl FnOnce(&SessionTerminal) -> bool,
    ) -> Option<Self> {
        let id = parsed(environment, ID_VARIABLE)?;
        let terminal = parsed(environment, TERMINAL_VARIABLE)?;
        is_own(&terminal).then(|| Self {
            id,
            depth: depth(environment, DEPTH_VARIABLE).unwrap_or(NonZeroU32::MIN),
        })
    }
}

/// How many sessions `environment` was handed down through, whatever
/// terminal it ended up in; 0 when it names none. Never below the depth of
/// the session it names.
pub fn inherited_depth(environment: &[(OsString, OsString)]) -> u32 {
    if inherited_id(environment).is_none() {
        return 0;
    }
    [INHERITED_DEPTH_VARIABLE, DEPTH_VARIABLE]
        .into_iter()
        .filter_map(|name| depth(environment, name))
        .max()
        .map_or(1, NonZeroU32::get)
}

/// The nonempty session ID `environment` names, whatever terminal it ended
/// up in, and even if it isn't a session ID.
pub fn inherited_id(environment: &[(OsString, OsString)]) -> Option<&OsStr> {
    lookup(environment, ID_VARIABLE).filter(|id| !id.is_empty())
}

fn parsed<T: FromStr>(environment: &[(OsString, OsString)], name: &str) -> Option<T> {
    lookup(environment, name)?.to_str()?.parse().ok()
}

fn lookup<'a>(environment: &'a [(OsString, OsString)], name: &str) -> Option<&'a OsStr> {
    environment
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_os_str())
}

fn depth(environment: &[(OsString, OsString)], name: &str) -> Option<NonZeroU32> {
    let text = lookup(environment, name)?.to_str()?;
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "550e8400-e29b-41d4-a716-446655440000";
    const TERMINAL: &str = "4321:987654321:34816";

    fn environment(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect()
    }

    #[test]
    fn a_session_terminal_reads_back_as_written_and_nothing_else_is_one() {
        let terminal = SessionTerminal {
            daemon_pid: 4321,
            daemon_started: 987_654_321,
            device: 34816,
        };
        assert_eq!(terminal.to_string(), TERMINAL);
        assert_eq!(TERMINAL.parse(), Ok(terminal));
        for text in ["", "1:2", "1:2:3:4", "x:2:3", "1:x:3", "1:2:x", "-1:2:3"] {
            assert!(text.parse::<SessionTerminal>().is_err(), "{text:?}");
        }
    }

    /// #681: only the terminal decides, and it's asked about the one the
    /// environment names.
    #[test]
    fn a_process_is_inside_the_named_session_only_on_its_terminal() {
        let named = environment(&[
            (ID_VARIABLE, ID),
            (DEPTH_VARIABLE, "3"),
            (TERMINAL_VARIABLE, TERMINAL),
        ]);
        let mut asked = None;
        let inside = Enclosing::read(&named, |terminal| {
            asked = Some(*terminal);
            true
        });
        assert_eq!(asked, TERMINAL.parse().ok());
        let expected = Enclosing {
            id: ID.parse().unwrap(),
            depth: NonZeroU32::new(3).unwrap(),
        };
        assert_eq!(inside, Some(expected));
        assert_eq!(Enclosing::read(&named, |_| false), None);
    }

    #[test]
    fn an_environment_without_a_usable_id_and_terminal_names_no_session() {
        for pairs in [
            &[][..],
            &[(ID_VARIABLE, ID)],
            &[(TERMINAL_VARIABLE, TERMINAL)],
            &[(ID_VARIABLE, ID), (TERMINAL_VARIABLE, "elsewhere")],
            &[(ID_VARIABLE, "outer"), (TERMINAL_VARIABLE, TERMINAL)],
            &[(ID_VARIABLE, ""), (TERMINAL_VARIABLE, TERMINAL)],
        ] {
            assert_eq!(
                Enclosing::read(&environment(pairs), |_| true),
                None,
                "{pairs:?}"
            );
        }
    }

    #[test]
    fn a_missing_or_malformed_depth_is_one() {
        let named = [(ID_VARIABLE, ID), (TERMINAL_VARIABLE, TERMINAL)];
        let depth = |pairs: &[(&str, &str)]| {
            Enclosing::read(&environment(pairs), |_| true).map(|inside| inside.depth.get())
        };
        assert_eq!(depth(&named), Some(1));
        for malformed in ["", "no", "0", "-1", " 2", "+2", "4294967296"] {
            let pairs = [&named[..], &[(DEPTH_VARIABLE, malformed)]].concat();
            assert_eq!(depth(&pairs), Some(1), "{malformed:?}");
        }
    }

    /// The inherited depth needs no terminal, and is the larger of the two
    /// the environment states.
    #[test]
    fn the_inherited_depth_counts_every_session_the_environment_came_through() {
        let depth = |pairs: &[(&str, &str)]| inherited_depth(&environment(pairs));
        let (id, own) = ((ID_VARIABLE, "outer"), DEPTH_VARIABLE);
        assert_eq!(depth(&[]), 0);
        assert_eq!(depth(&[(own, "7"), (INHERITED_DEPTH_VARIABLE, "7")]), 0);
        assert_eq!(depth(&[(ID_VARIABLE, ""), (own, "7")]), 0);
        assert_eq!(depth(&[id]), 1);
        assert_eq!(depth(&[id, (own, "2")]), 2);
        assert_eq!(depth(&[id, (own, "1"), (INHERITED_DEPTH_VARIABLE, "3")]), 3);
        assert_eq!(depth(&[id, (own, "3"), (INHERITED_DEPTH_VARIABLE, "1")]), 3);
    }
}
