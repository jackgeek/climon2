//! The provider's program as a process: starting it with nothing of the
//! plugin's but its own streams, asking it to end, ending it, and seeing it
//! end while its number is still its own.
use crate::Stopping;
use std::{
    io::{self, PipeWriter},
    process::Command,
};

/// One started program.
pub(crate) struct Process(os::Process);

impl Process {
    /// Starts what `command` names by a full path, with the arguments and
    /// the variables it has. It has no input, and prints to `output` and
    /// `errors`, which nothing here holds open afterwards.
    ///
    /// On Windows it runs in a console process group of its own and, with
    /// everything it starts, in a job of its own inside the plugin's. It
    /// inherits those three streams and no other handle. Only an `.exe` file
    /// is started there.
    pub(crate) fn start(
        command: Command,
        output: PipeWriter,
        errors: PipeWriter,
    ) -> io::Result<Self> {
        os::Process::start(command, output, errors).map(Self)
    }

    /// Asks the program, which must not have been reaped, to end by itself,
    /// and says whether it was asked. On Linux and macOS it is sent the
    /// signal of `stopping`. On Windows it is sent Ctrl+Break, with whatever
    /// it started that still is in its console process group. Not asked, for
    /// [`Stopping::AtOnce`] or because it has no console, it is the caller's
    /// to kill.
    pub(crate) fn ask(&self, stopping: Stopping) -> bool {
        self.0.ask(stopping)
    }

    /// Ends the program, if it has not ended. On Windows that ends
    /// everything it started too, also after its own end; on Linux and macOS
    /// what it started is left to the end of the plugin's process group.
    pub(crate) fn kill(&mut self) {
        self.0.kill();
    }

    /// Waits for the end of the program, lets go of its number, and gives
    /// the code it exited with, which it has none of after a signal.
    pub(crate) fn reap(&mut self) -> Option<i32> {
        self.0.reap()
    }

    /// A watch over the program, which must not have been reaped.
    pub(crate) fn watch(&self) -> io::Result<Watch> {
        self.0.watch().map(Watch)
    }
}

/// Waits for one program to end, on a thread of its own.
pub(crate) struct Watch(os::Watch);

impl Watch {
    /// Returns when the program has ended. It is left to be reaped, so until
    /// then its number names nothing else.
    pub(crate) fn wait(self) {
        self.0.wait();
    }
}

#[cfg(unix)]
#[path = "process.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "process.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
