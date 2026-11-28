//! The hand-over seam (ADR 0003; spec #488, #509): what a relay restarting
//! for an upgrade gives the relay of the new version that takes its place in
//! the same terminal: its bound listener and its home's lock. The port never
//! closes, so a hub monitor that dials during the restart waits in the
//! listener's queue for the new relay, and no second relay can start in the
//! home in between.
//!
//! - [`Handover::pass`] gives both up to the program a command runs, and
//!   names them in that command's environment as [`VARIABLE`].
//! - [`Handover::take`] takes them in that program, once each has proved to
//!   be what it is named as.
//!
//! On macOS and Linux the relay replaces itself by exec, so the descriptors
//! stay open across it, at the same numbers. Windows (#551) hands the same
//! two over to a relay the old one starts and waits for.

use crate::{home_lock::Held, link_socket::LinkListener};
use std::{
    ffi::OsStr,
    fs::File,
    io,
    mem::ManuallyDrop,
    net::TcpListener,
    os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd, RawFd},
    path::Path,
    process::Command,
};

/// The environment variable that names the handed-over descriptors: the
/// listener's, a comma, then the lock's.
pub const VARIABLE: &str = "CLIMON2_RELAY_HANDOVER";

/// A relay's listener and its home's lock, on their way to the relay that
/// takes its place.
#[derive(Debug)]
pub struct Handover {
    listener: LinkListener,
    lock: Held,
}

impl Handover {
    pub fn new(listener: LinkListener, lock: Held) -> Self {
        Self { listener, lock }
    }

    pub fn into_parts(self) -> (LinkListener, Held) {
        (self.listener, self.lock)
    }

    /// Gives the listener and the lock up to the program `command` runs:
    /// both stay open across exec, and `command`'s environment names them.
    /// This process no longer owns either, so neither closes when the
    /// program is started some other way; one that cannot be handed is
    /// closed.
    pub fn pass(self, command: &mut Command) -> io::Result<()> {
        let listener = inheritable(self.listener.into_socket().into())?;
        let lock = inheritable(self.lock.into_file().into())?;
        command.env(VARIABLE, format!("{listener},{lock}"));
        Ok(())
    }

    /// The hand-over `value`, [`VARIABLE`]'s value, names: a listening TCP
    /// socket, then a descriptor that holds the lock on the file at `lock`.
    /// Neither descriptor is kept open by a program this process starts. A
    /// value that names anything else is an error, and leaves every
    /// descriptor it named open and untouched.
    pub fn take(value: &OsStr, lock: &Path) -> io::Result<Self> {
        let (listener, held) = named(value)?;
        // SAFETY: the relay that restarted gave both descriptors up, by
        // `pass`, to this process. Each stays unowned, so open, until both
        // have proved to be what they are named as.
        let (socket, file) = unsafe {
            (
                ManuallyDrop::new(TcpListener::from_raw_fd(listener)),
                ManuallyDrop::new(File::from_raw_fd(held)),
            )
        };
        LinkListener::check_handed(&socket)?;
        Held::check_handed(&file, lock)?;
        Self::owned(
            ManuallyDrop::into_inner(socket),
            ManuallyDrop::into_inner(file),
        )
    }

    /// The hand-over of `socket` and `file`, once both have proved to be
    /// what they were named as: neither stays open across a later exec.
    fn owned(socket: TcpListener, file: File) -> io::Result<Self> {
        let listener = LinkListener::from_handed(socket)?;
        let lock = Held::from_handed(file);
        close_on_exec(listener.descriptor(), true)?;
        close_on_exec(lock.descriptor(), true)?;
        Ok(Self { listener, lock })
    }
}

/// The number of `descriptor`, now open across exec and owned by nobody.
fn inheritable(descriptor: OwnedFd) -> io::Result<RawFd> {
    close_on_exec(descriptor.as_raw_fd(), false)?;
    Ok(descriptor.into_raw_fd())
}

/// Whether `descriptor` closes when this process becomes another program.
fn close_on_exec(descriptor: RawFd, close: bool) -> io::Result<()> {
    let flags = [0, libc::FD_CLOEXEC][usize::from(close)];
    // SAFETY: F_SETFD only sets the descriptor's flags.
    crate::syscall::checked(unsafe { libc::fcntl(descriptor, libc::F_SETFD, flags) }).map(|_| ())
}

/// The listener's and the lock's descriptors `value` names; a value that
/// names no two is invalid input.
fn named(value: &OsStr) -> io::Result<(RawFd, RawFd)> {
    descriptors(value).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{VARIABLE} does not name two descriptors: {value:?}"),
        )
    })
}

/// The listener's and the lock's descriptors in `value`: two numbers above
/// standard error's, a comma between them.
fn descriptors(value: &OsStr) -> Option<(RawFd, RawFd)> {
    let (listener, lock) = value.to_str()?.split_once(',')?;
    let number = |text: &str| text.parse().ok().filter(|number| *number > 2);
    Some((number(listener)?, number(lock)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_names_two_descriptors_above_standard_error() {
        let named = |text: &str| descriptors(OsStr::new(text));
        assert_eq!(named("3,4"), Some((3, 4)));
        assert_eq!(named("17,9"), Some((17, 9)));
        for refused in [
            "", "3", "3,", ",4", "3;4", "2,4", "3,2", "a,4", "3,4,5", "-1,4",
        ] {
            assert_eq!(named(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn a_value_that_is_not_text_names_nothing() {
        use std::os::unix::ffi::OsStrExt;
        assert_eq!(descriptors(OsStr::from_bytes(b"3,\xff")), None);
    }
}
