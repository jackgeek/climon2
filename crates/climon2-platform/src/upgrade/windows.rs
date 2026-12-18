//! The upgrade restart on Windows (#551; ADR 0013, decision 5): Windows
//! cannot replace a running process, so the new version's program is
//! started with the handed-over handles in its handle list, and this
//! process waits for it as every Windows hand-off waits
//! (docs/for-humans/windows/lifecycle.md, "Hand-offs") and exits with its
//! status.
use crate::handover::{self, Handover};
use std::{ffi::OsStr, io, process::Command};

/// Starts `command`'s program in this console, handed `handover`, waits
/// for it and exits with its status ([`Handover::replace`]). Returns only
/// the reason it could not start it: the hand-over's own, or that of the
/// start.
pub fn in_place(command: Command, handover: io::Result<Handover>) -> io::Error {
    match handover {
        Ok(handover) => handover.replace(command),
        Err(error) => error,
    }
}

/// Whether an environment variable named `name` is the hand-over:
/// [`handover::VARIABLE`] in any case, as Windows names are
/// case-insensitive.
pub(super) fn names_handover(name: &OsStr) -> bool {
    name.eq_ignore_ascii_case(handover::VARIABLE)
}

#[cfg(test)]
mod tests {
    use crate::{handover, upgrade::handed};
    use std::ffi::OsString;

    /// REV-08-W (#551): a program started by one restarting for an upgrade
    /// finds the hand-over in its environment, whatever the case of its
    /// name, the last one set winning; any other program finds none.
    #[test]
    fn rev_08_w_the_hand_over_is_found_by_its_name_in_any_case() {
        let pair = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
        let environment = [
            pair("PATH", r"C:\Windows"),
            pair(handover::VARIABLE, "4,8"),
            pair(&handover::VARIABLE.to_ascii_lowercase(), "12,16"),
        ];
        assert_eq!(handed(&environment), Some(&OsString::from("12,16")));
        assert_eq!(handed(&environment[..2]), Some(&OsString::from("4,8")));
        assert_eq!(handed(&environment[..1]), None);
    }
}
