//! The upgrade restart on macOS and Linux (#509): the new version's program
//! replaces this process by exec, so the handed-over descriptors stay open
//! across it at the same numbers.
use crate::{
    descriptor_limit,
    handover::{self, Handover},
};
use std::{ffi::OsStr, io, os::unix::process::CommandExt, process::Command};

/// Runs `command` in this process's place, handed `handover`: the listeners
/// and the lock stay open across exec and `command`'s environment names
/// them. The new program raises the user's own descriptor limit, not this
/// one's, so the limit this process had before it raised its own is put
/// back first (#1256). Returns only the reason it could not: the
/// hand-over's own, or that of the exec.
pub fn in_place(mut command: Command, handover: io::Result<Handover>) -> io::Error {
    let handed = handover
        .and_then(|handover| handover.pass(&mut command))
        .and_then(|()| descriptor_limit::restore());
    handed.err().unwrap_or_else(|| command.exec())
}

/// Whether an environment variable named `name` is the hand-over: only
/// [`handover::VARIABLE`] exactly, as Unix names are case-sensitive.
pub(super) fn names_handover(name: &OsStr) -> bool {
    name == handover::VARIABLE
}

#[cfg(test)]
mod tests {
    use crate::{handover, upgrade::handed};
    use std::ffi::OsString;

    /// REV-08 (#509): a program started by one restarting for an upgrade
    /// finds the hand-over in its environment by its exact name, the last
    /// one set winning; any other program finds none.
    #[test]
    fn rev_08_the_hand_over_is_found_by_its_exact_name() {
        let pair = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
        let environment = [
            pair("PATH", "/usr/bin"),
            pair(handover::VARIABLE, "4,8"),
            pair(handover::VARIABLE, "12,16"),
            pair(&handover::VARIABLE.to_ascii_lowercase(), "20,24"),
        ];
        assert_eq!(handed(&environment), Some(&OsString::from("12,16")));
        assert_eq!(handed(&environment[..2]), Some(&OsString::from("4,8")));
        assert_eq!(handed(&environment[..1]), None);
        assert_eq!(handed(&environment[3..]), None, "names differ in case");
    }
}
