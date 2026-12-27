//! Linux and macOS: a signal asks a program to end, and `waitid` sees its
//! end without taking it.
use crate::Stopping;
use std::{io, process::Child};

pub(super) struct Watch(libc::id_t);

impl Watch {
    pub(super) fn over(child: &Child) -> io::Result<Self> {
        Ok(Self(child.id()))
    }

    /// One call is enough: a plugin handles no signal that could interrupt
    /// it.
    pub(super) fn wait(self) {
        // waitid writes one siginfo_t, for which all zeroes is a value.
        unsafe {
            let mut info = std::mem::zeroed::<libc::siginfo_t>();
            let look = libc::WEXITED | libc::WNOWAIT;
            libc::waitid(libc::P_PID, self.0, &raw mut info, look);
        }
    }
}

pub(super) fn ask(child: &Child, stopping: Stopping) -> bool {
    let signal = match stopping {
        Stopping::Interrupt => libc::SIGINT,
        Stopping::Terminate => libc::SIGTERM,
    };
    // kill takes no pointers. The child has not been waited for, so the
    // number is still its own.
    unsafe { libc::kill(child.id().cast_signed(), signal) == 0 }
}
