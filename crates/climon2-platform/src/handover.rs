//! The hand-over seam (ADR 0003; spec #488, #509, #551): what a relay
//! restarting for an upgrade gives the relay of the new version that takes
//! its place in the same terminal: its bound listeners, one per address it
//! listens on, and its home's lock. The port never closes, so a hub monitor
//! that dials during the restart waits in the listener's queue for the new
//! relay, and no second relay can start in the home in between.
//!
//! The web monitor hands over the same way (spec #1300; resolution #238,
//! item 9): its listeners on the two loopback addresses, as plain sockets
//! ([`Handover::of_sockets`]), and its own home lock. Each program takes
//! only a hand-over whose lock is the one it names, so neither takes the
//! other's. Where this page says relay, the same holds for the web monitor.
//!
//! - [`Handover::restart`] gives both up to the program a command runs,
//!   names them in that program's environment as [`VARIABLE`], and hands
//!   this process's place to it.
//! - [`handed`] finds that value in the new program's environment, and
//!   [`Handover::take`] takes them there, once each has proved to be what it
//!   is named as.
//!
//! Only the program the command runs gets them (#1742, #1763): no other
//! program this process starts, before the restart or after the hand-over
//! is taken, holds the lock or a listener.
//!
//! What differs. On macOS and Linux (`handover.unix.rs`) the relay replaces
//! itself by exec, so the descriptors stay open across it, at the same
//! numbers, and the value names those numbers. In this process every
//! descriptor closes on exec until the command, as its last step before it
//! becomes the program, opens them across exec; the limit is that a
//! program another thread starts in that moment gets them too. Windows
//! (`handover.windows.rs`) cannot replace a running process: the old relay
//! starts the new one and waits for it, and the new relay copies the
//! handles from the old one, which the value names by its process ID and
//! start time. No handle is ever inheritable; the old relay must still run
//! when the new one takes over.

use crate::{home_lock::Held, link_socket::LinkListener};
use std::{
    ffi::{OsStr, OsString},
    io,
    net::TcpListener,
    path::Path,
    process::Command,
};

/// The environment variable that names the hand-over. Its value is the
/// platform's: on macOS and Linux each listener's descriptor, then the
/// lock's, a comma between each two; on Windows the process ID of the relay
/// that hands over, a colon, its start time in microseconds since the Unix
/// epoch, a colon, then its handles in the same order. Every number is in
/// decimal.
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

    /// The hand-over of a program whose listeners are plain sockets, as
    /// the web monitor's on its two loopback addresses are (spec #1300,
    /// resolution #238, item 9): `listeners`, bound and listening, and
    /// `lock`.
    pub fn of_sockets(listeners: Vec<TcpListener>, lock: Held) -> Self {
        let listeners = listeners.into_iter().map(LinkListener::of_socket);
        Self::new(listeners.collect(), lock)
    }

    /// The listeners as plain sockets, and the lock. The accept of one
    /// that was taken ([`Self::take`]) never waits.
    pub fn into_sockets(self) -> (Vec<TcpListener>, Held) {
        let listeners = self.listeners.into_iter().map(LinkListener::into_socket);
        (listeners.collect(), self.lock)
    }

    /// Hands this process's place to `command`'s program, as
    /// [`crate::handoff::replace`] does, having given it the listeners and
    /// the lock: its environment names them as [`VARIABLE`], over this
    /// process's own. On success the caller never runs again: on macOS and
    /// Linux the program replaces this process; on Windows this process
    /// starts it in this console, waits for it and exits with its status,
    /// all 32 bits of it. Returns only the reason the program could not be
    /// started; nothing falls back, and this process no longer owns the
    /// listeners or the lock.
    pub fn restart(self, command: Command) -> io::Error {
        os::restart(self, command)
    }

    /// Gives the listeners and the lock up to the program `command` runs,
    /// and to no other, as [`Self::restart`] does before it starts it:
    /// `command`'s environment names them as [`VARIABLE`]. This process no
    /// longer owns any of them, so none closes when the program is started
    /// some other way, or never. For tests, which take the value back in
    /// this process.
    #[cfg(feature = "test-hooks")]
    pub fn pass(self, command: &mut Command) -> io::Result<()> {
        os::pass(self, command)
    }

    /// The hand-over `value`, [`VARIABLE`]'s value, names: listening TCP
    /// sockets, then the lock on the file at `lock`, held. No program this
    /// process starts later gets one. A value that names anything else is
    /// an error, and leaves everything it named open and untouched; so, on
    /// Windows, is one whose relay no longer runs.
    pub fn take(value: &OsStr, lock: &Path) -> io::Result<Self> {
        os::take(value, lock)
    }
}

/// The hand-over `environment` names, if a relay restarting for an upgrade
/// started this one: the value of its last variable named [`VARIABLE`]. On
/// macOS and Linux a name matches exactly; on Windows, as Windows names
/// variables, in any case.
pub fn handed(environment: &[(OsString, OsString)]) -> Option<&OsString> {
    let (_, value) = environment
        .iter()
        .rev()
        .find(|(name, _)| os::names_variable(name))?;
    Some(value)
}

#[path = "handover.value.rs"]
mod value;

#[cfg(unix)]
#[path = "handover.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "handover.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
