//! The plugin process start seam (#2396, spec #2370 "Starting"): a
//! transport plugin's program as a process its host owns. A plugin is a
//! third party's program, so the start gives it as little of the host as
//! a program can be given, and the host can always end it.
//!
//! [`start`] runs the file itself, by its full path: no shell, and nothing
//! is looked up on `PATH`. The program gets:
//!
//! - one argument, [`ONLY_ARGUMENT`];
//! - the host's environment as it is, with no variable added;
//! - the folder the host names as its working directory;
//! - three pipes as its standard streams, and no other descriptor of the
//!   host's;
//! - a process group of its own, or a job of its own on Windows, which
//!   [`Process::kill`] ends whole. In this module "group" means either.
//!
//! No call of a [`Process`] waits for the plugin: a write hands over what
//! the pipe takes now, and a read gives what the pipe holds now, at most
//! [`MOST_READ`] bytes. Only [`Process::kill`] waits, for a process the
//! system has already been told to end.
//!
//! What ends a plugin when its host is gone without a kill differs
//! ([`ENDS_WITH_HOST`]):
//!
//! - **Linux** (`plugin_process.linux.rs`): a guard process shares the
//!   plugin's group and ends that group the moment the host is gone,
//!   however it went. It needs Linux 5.9; before that there is none.
//! - **macOS** (`plugin_process.macos.rs`): nothing does. A plugin sees its
//!   standard input close, which the contract tells it to obey; one that
//!   does not can outlive a host that was killed. That is a stated limit
//!   (ADR 0028).
//! - **Windows** (`plugin_process.windows.rs`): the system ends the
//!   plugin's job the moment the host is gone, however it went.
//!
//! On Windows the plugin also gets a console of its own with no window, so
//! none appears for it or for a console program it starts, and neither
//! reaches the terminal its host runs in.
//!
//! What the seam does not do: it is no sandbox. The plugin runs as the
//! user. On Unix a process it moves out of its group is not ended with it;
//! nothing it starts leaves a Windows job, but a program it asks another
//! program to start, such as a service, is in none.
use std::{io, path::Path};

/// The one argument every plugin is started with (#905, item 43).
pub const ONLY_ARGUMENT: &str = "serve";

/// The most bytes one [`Process::output`] or [`Process::diagnostics`]
/// gives.
pub const MOST_READ: usize = 32_768;

/// Whether this platform ends a plugin's whole group when its host is gone
/// without having killed it.
pub const ENDS_WITH_HOST: bool = os::ENDS_WITH_HOST;

/// One look at a pipe a plugin writes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Output {
    Bytes(Vec<u8>),
    /// Nothing yet.
    Nothing,
    /// Every writer closed it. The standard output is also closed once the
    /// plugin itself has exited and what it held then is given, whatever
    /// the plugin left running still holds it (#2537).
    Closed,
}

/// A started plugin. Dropping it kills it.
pub struct Process {
    started: os::Process,
    /// Set once the plugin's own process has exited: how much of what its
    /// standard output held then has still to be given.
    owed: Option<usize>,
}

/// Starts the plugin `program`, a full path, with `home` as its working
/// directory.
pub fn start(program: &Path, home: &Path) -> io::Result<Process> {
    run(program, home, &[ONLY_ARGUMENT])
}

/// Starts the plugin `program` as [`start`] does, but with no argument at
/// all: as someone who runs it by hand would. Only `c2 plugin check` does
/// this (#2435), to see that such a plugin says what it is and exits. No
/// host serves with one.
pub fn start_by_hand(program: &Path, home: &Path) -> io::Result<Process> {
    run(program, home, &[])
}

fn run(program: &Path, home: &Path, arguments: &[&str]) -> io::Result<Process> {
    if !program.is_absolute() {
        // A bare name would be looked up on `PATH`.
        let message = "a plugin is started by its full path";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    }
    let started = os::start(program, home, arguments)?;
    Ok(Process {
        started,
        owed: None,
    })
}

impl Process {
    /// Hands the plugin's standard input as much of `bytes` as it takes
    /// now, and says how much that was: 0 when it takes none.
    pub fn send(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.started.send(bytes)
    }

    /// Closes the plugin's standard input.
    pub fn close(&mut self) {
        self.started.close();
    }

    /// What the plugin's standard output holds now. Once the plugin's own
    /// process has exited this is closed as soon as what it wrote is given,
    /// even while a process it started holds the pipe open or goes on
    /// writing: that is what has the host end the group.
    pub fn output(&mut self) -> Output {
        self.note_exit();
        if self.owed == Some(0) {
            return Output::Closed;
        }
        let seen = self.started.output(self.owed.unwrap_or(MOST_READ));
        if let (Some(owed), Output::Bytes(bytes)) = (&mut self.owed, &seen) {
            *owed -= bytes.len();
        }
        seen
    }

    /// The first time the plugin's own process is seen to have exited, notes
    /// how much its standard output holds: all the plugin wrote is in it.
    fn note_exit(&mut self) {
        if self.owed.is_none() && self.started.exited() {
            self.owed = Some(self.started.unread());
        }
    }

    /// What the plugin's standard error holds now.
    pub fn diagnostics(&mut self) -> Output {
        self.started.diagnostics()
    }

    /// How many processes the plugin started still run, in the group a kill
    /// ends. The plugin's own process is never counted, and neither is
    /// anything it moved out of the group.
    pub fn left_running(&self) -> io::Result<usize> {
        self.started.left_running()
    }

    /// Ends the plugin's whole process group at once, and waits until the
    /// plugin's own process is gone. Calling it again does nothing.
    pub fn kill(&mut self) {
        self.started.kill();
    }
}

#[cfg(target_os = "linux")]
#[path = "plugin_process.linux.rs"]
mod linux;
#[cfg(unix)]
#[path = "plugin_process.unix.rs"]
mod unix;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "plugin_process.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "plugin_process.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
