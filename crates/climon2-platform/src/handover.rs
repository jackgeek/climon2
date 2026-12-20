//! The hand-over seam (ADR 0003; spec #488, #509): what a relay restarting
//! for an upgrade gives the relay of the new version that takes its place in
//! the same terminal: its bound listeners, one per address it listens on,
//! and its home's lock. The port never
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
//!
//! Only the program the command runs gets them (#1742). In this process
//! every descriptor closes on exec, before the hand-over, while it is
//! prepared and after it is taken, so no other program this process starts
//! holds the lock or a listener. The command itself opens them across
//! exec, as its last step before it becomes the program: in the child it
//! starts, or, when the command replaces this process, in this process.
//! The limit is that last case: from that step until the exec a moment
//! later, a program another thread starts would get them too. The relay's
//! own code starts no other program.

use crate::{home_lock::Held, link_socket::LinkListener};
use std::{
    ffi::OsStr,
    fs::File,
    io,
    mem::ManuallyDrop,
    net::TcpListener,
    os::{
        fd::{AsRawFd, FromRawFd, IntoRawFd, RawFd},
        unix::process::CommandExt,
    },
    path::Path,
    process::Command,
};

/// The environment variable that names the handed-over descriptors: each
/// listener's, then the lock's, a comma between each two. With one listener
/// it is the value a relay that listened on one address always handed over.
pub const VARIABLE: &str = "CLIMON2_RELAY_HANDOVER";

/// A relay's listeners and its home's lock, on their way to the relay that
/// takes its place.
#[derive(Debug)]
pub struct Handover {
    listeners: Vec<LinkListener>,
    lock: Held,
}

impl Handover {
    pub fn new(listeners: Vec<LinkListener>, lock: Held) -> Self {
        Self { listeners, lock }
    }

    pub fn into_parts(self) -> (Vec<LinkListener>, Held) {
        (self.listeners, self.lock)
    }

    /// Gives the listeners and the lock up to the program `command` runs,
    /// and to no other: `command`'s environment names them, and `command`
    /// opens them across exec as its last step before it becomes the
    /// program. Until then each still closes on exec in this process. This
    /// process no longer owns any of them, so none closes when the program
    /// is started some other way, or never.
    pub fn pass(self, command: &mut Command) {
        let mut handed: Vec<RawFd> = self
            .listeners
            .into_iter()
            .map(|listener| listener.into_socket().into_raw_fd())
            .collect();
        handed.push(self.lock.into_file().into_raw_fd());
        let numbers: Vec<_> = handed.iter().map(RawFd::to_string).collect();
        command.env(VARIABLE, numbers.join(","));
        // SAFETY: after a fork the hook only sets descriptor flags with
        // `fcntl`, which is async-signal-safe, and reads numbers this
        // process stored before it; it allocates nothing and takes no lock.
        unsafe { command.pre_exec(move || open_across_exec(&handed)) };
    }

    /// The hand-over `value`, [`VARIABLE`]'s value, names: listening TCP
    /// sockets, then a descriptor that holds the lock on the file at `lock`.
    /// No descriptor is kept open by a program this process starts. A value
    /// that names anything else is an error, and leaves every descriptor it
    /// named open and untouched.
    pub fn take(value: &OsStr, lock: &Path) -> io::Result<Self> {
        let (listeners, held) = named(value)?;
        // SAFETY: the relay that restarted gave every descriptor up, by
        // `pass`, to this process. Each stays unowned, so open, until all
        // have proved to be what they are named as.
        let (sockets, file) = unsafe {
            let sockets: Vec<_> = listeners
                .iter()
                .map(|listener| ManuallyDrop::new(TcpListener::from_raw_fd(*listener)))
                .collect();
            (sockets, ManuallyDrop::new(File::from_raw_fd(held)))
        };
        for socket in &sockets {
            LinkListener::check_handed(socket)?;
        }
        Held::check_handed(&file, lock)?;
        Self::owned(
            sockets.into_iter().map(ManuallyDrop::into_inner).collect(),
            ManuallyDrop::into_inner(file),
        )
    }

    /// The hand-over of `sockets` and `file`, once all have proved to be
    /// what they were named as: none stays open across a later exec.
    fn owned(sockets: Vec<TcpListener>, file: File) -> io::Result<Self> {
        close_on_exec(file.as_raw_fd(), true)?;
        let lock = Held::from_handed(file);
        let mut listeners = Vec::new();
        for socket in sockets {
            let listener = LinkListener::from_handed(socket)?;
            close_on_exec(listener.descriptor(), true)?;
            listeners.push(listener);
        }
        Ok(Self { listeners, lock })
    }
}

/// Opens every one of `handed` across exec, in the process about to become
/// the program they are handed to.
fn open_across_exec(handed: &[RawFd]) -> io::Result<()> {
    handed
        .iter()
        .try_for_each(|descriptor| close_on_exec(*descriptor, false))
}

/// Whether `descriptor` closes when this process becomes another program.
fn close_on_exec(descriptor: RawFd, close: bool) -> io::Result<()> {
    let flags = [0, libc::FD_CLOEXEC][usize::from(close)];
    // SAFETY: F_SETFD only sets the descriptor's flags.
    crate::syscall::checked(unsafe { libc::fcntl(descriptor, libc::F_SETFD, flags) }).map(|_| ())
}

/// The listeners' and the lock's descriptors `value` names; a value that
/// names no listener and lock is invalid input.
fn named(value: &OsStr) -> io::Result<(Vec<RawFd>, RawFd)> {
    descriptors(value).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{VARIABLE} does not name a listener and a lock: {value:?}"),
        )
    })
}

/// The listeners' and the lock's descriptors in `value`: at least two
/// numbers above standard error's, none twice, a comma between each two,
/// the lock's last.
fn descriptors(value: &OsStr) -> Option<(Vec<RawFd>, RawFd)> {
    crate::handover_value::listeners_and_lock(value, |text| {
        text.parse().ok().filter(|number: &RawFd| *number > 2)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_names_listeners_and_a_lock_above_standard_error() {
        let named = |text: &str| descriptors(OsStr::new(text));
        assert_eq!(named("3,4"), Some((vec![3], 4)));
        assert_eq!(named("17,9"), Some((vec![17], 9)));
        assert_eq!(named("3,4,5"), Some((vec![3, 4], 5)));
        for refused in [
            "", "3", "3,", ",4", "3;4", "2,4", "3,2", "a,4", "-1,4", "3,4,", "3,3", "3,4,3",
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
