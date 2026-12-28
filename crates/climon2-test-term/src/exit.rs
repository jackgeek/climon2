//! Waits on child processes that give up as give-up code does, so a wedged child fails its
//! test instead of hanging it or outliving it.
use nix::{
    libc,
    sys::signal::{self, Signal},
    unistd::Pid,
};
use std::{
    io,
    os::unix::process::ExitStatusExt,
    process::{Child, ExitStatus},
};

/// A child of this process, which only this process can reap: a spawned `Child`, or the PID
/// of a child spawned another way, such as a session daemon.
pub trait ChildProcess {
    fn pid(&self) -> u32;
}

impl ChildProcess for Child {
    fn pid(&self) -> u32 {
        self.id()
    }
}

impl ChildProcess for u32 {
    fn pid(&self) -> u32 {
        *self
    }
}

/// Reaps `child` once it exits, polling as [`crate::give_up`] does. A child
/// still running when that gives up is killed and reaped, and `None` is
/// returned.
pub fn exited(child: impl ChildProcess) -> Option<ExitStatus> {
    exited_polled(child, |poll| crate::give_up::poll_for(poll))
}

/// [`exited`], polling with `poll_for`, which gives `None` once it gives up
/// on the child: a test of the wedged case gives up at once.
pub fn exited_polled(
    child: impl ChildProcess,
    poll_for: impl FnOnce(&mut dyn FnMut() -> Option<ExitStatus>) -> Option<ExitStatus>,
) -> Option<ExitStatus> {
    let pid = child.pid();
    let status = poll_for(&mut || reap(pid, libc::WNOHANG));
    if status.is_none() {
        signal::kill(Pid::from_raw(pid as i32), Signal::SIGKILL).expect("kill a wedged child");
        reap(pid, 0);
    }
    status
}

/// The child's status once it has exited, or `None` while `WNOHANG` finds it running.
fn reap(pid: u32, options: libc::c_int) -> Option<ExitStatus> {
    let mut status = 0;
    loop {
        match unsafe { libc::waitpid(pid as libc::pid_t, &mut status, options) } {
            0 => return None,
            -1 => {
                let error = io::Error::last_os_error();
                assert_eq!(
                    error.kind(),
                    io::ErrorKind::Interrupted,
                    "wait for {pid}: {error}"
                );
            }
            _ => return Some(ExitStatus::from_raw(status)),
        }
    }
}
