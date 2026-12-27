//! Linux and macOS: a signal asks a program to end, and `waitid` sees its
//! end without taking it.
use crate::Stopping;
use std::{
    io::{self, PipeWriter},
    process::{Child, Command, Stdio},
};

pub(super) struct Process(Child);

impl Process {
    /// The standard library closes every descriptor of the plugin's that the
    /// program is not given. `command` holds the plugin's ends of the two
    /// pipes and is gone when this returns.
    pub(super) fn start(
        mut command: Command,
        output: PipeWriter,
        errors: PipeWriter,
    ) -> io::Result<Self> {
        let command = command.stdin(Stdio::null()).stdout(output).stderr(errors);
        command.spawn().map(Self)
    }

    pub(super) fn ask(&self, stopping: Stopping) -> bool {
        let signal = match stopping {
            Stopping::Interrupt => libc::SIGINT,
            Stopping::Terminate | Stopping::AtOnce => libc::SIGTERM,
        };
        // kill takes no pointers. The child has not been waited for, so the
        // number is still its own.
        unsafe { libc::kill(self.0.id().cast_signed(), signal) == 0 }
    }

    pub(super) fn kill(&mut self) {
        // One that is gone already needs no kill.
        let _ = self.0.kill();
    }

    pub(super) fn reap(&mut self) -> Option<i32> {
        self.0.wait().ok()?.code()
    }

    pub(super) fn watch(&self) -> io::Result<Watch> {
        Ok(Watch(self.0.id()))
    }
}

pub(super) struct Watch(libc::id_t);

impl Watch {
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
