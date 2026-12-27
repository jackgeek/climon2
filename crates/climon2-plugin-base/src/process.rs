//! What a provider's program needs of the operating system and the standard
//! library does not give: asking it to end, and seeing it end while its
//! number is still its own.
use crate::Stopping;
use std::{io, process::Child};

/// Waits for one program to end, on a thread of its own.
pub(crate) struct Watch(os::Watch);

impl Watch {
    /// A watch over `child`, which must not have been waited for.
    pub(crate) fn over(child: &Child) -> io::Result<Self> {
        os::Watch::over(child).map(Self)
    }

    /// Returns when the program has ended. It is left to be waited for, so
    /// until then its number names nothing else.
    pub(crate) fn wait(self) {
        self.0.wait();
    }
}

/// Asks `child`, which must not have been waited for, to end by itself, and
/// says whether it was asked. On Linux and macOS it is sent the signal of
/// `stopping`. On Windows there is no way to ask yet (#2443), and the
/// caller kills it.
pub(crate) fn ask(child: &Child, stopping: Stopping) -> bool {
    os::ask(child, stopping)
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
