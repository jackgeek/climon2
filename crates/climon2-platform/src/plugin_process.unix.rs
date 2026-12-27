//! The plugin process start that Linux and macOS share: the program run by
//! its full path with its one argument, three pipes that never make the
//! host wait, and a process group that a kill ends whole. Each system's
//! guard, if it has one, is `super::os::Guard`.
//!
//! The host's writes to a plugin that has gone fail with an error only in
//! a host that ignores `SIGPIPE`, as every Rust program does from its
//! start.
use super::{MOST_READ, Output, os::Guard};
use crate::{
    process::unix::{before_fork, close_all_on_exec, running_in_group},
    syscall::checked,
};
use std::{
    io::{self, Read, Write},
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::Path,
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio},
};

pub(in crate::plugin_process) struct Process {
    /// The plugin's own process. Only the kill waits for it, so until then
    /// its number names nothing else, whether or not it has exited.
    child: Child,
    /// The plugin's process group, whose leader is waited for only by the
    /// kill too: none once that is done, as the number may then be another
    /// group's.
    group: Option<libc::pid_t>,
    guard: Guard,
    /// The plugin's standard input, until it is closed.
    input: Option<ChildStdin>,
    output: ChildStdout,
    diagnostics: ChildStderr,
}

pub(in crate::plugin_process) fn start(
    program: &Path,
    home: &Path,
    arguments: &[&str],
) -> io::Result<Process> {
    let guard = Guard::new()?;
    let mut command = command(program, home, arguments, guard.group());
    before_fork();
    match command.spawn() {
        Ok(child) => owned(child, guard),
        Err(error) => {
            guard.dismiss();
            Err(error)
        }
    }
}

/// The started `child` as its host holds it, with `guard` over it.
fn owned(mut child: Child, guard: Guard) -> io::Result<Process> {
    let process = Process {
        group: guard.group().or(Some(child.id().cast_signed())),
        guard,
        input: child.stdin.take(),
        output: child.stdout.take().expect("a piped standard output"),
        diagnostics: child.stderr.take().expect("a piped standard error"),
        child,
    };
    // A failure drops the process, which kills it.
    process.never_wait()?;
    Ok(process)
}

/// `program` as a plugin is run: directly, with `arguments`, the host's
/// environment, `home` to work in, a pipe for each standard stream, and
/// `group` as its process group, or one of its own.
fn command(program: &Path, home: &Path, arguments: &[&str], group: Option<libc::pid_t>) -> Command {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .current_dir(home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(group.unwrap_or_default());
    // The hook makes only async-signal-safe calls. Spawn's own error pipe
    // is already close-on-exec, so it still reports a failed exec.
    unsafe {
        command.pre_exec(|| {
            close_all_on_exec();
            Ok(())
        });
    }
    command
}

impl Process {
    /// Makes the host's end of each pipe answer at once. The plugin's ends
    /// are other open files, and are left as they are.
    fn never_wait(&self) -> io::Result<()> {
        let input = self.input.as_ref().expect("a piped standard input");
        let ends = [
            input.as_raw_fd(),
            self.output.as_raw_fd(),
            self.diagnostics.as_raw_fd(),
        ];
        for end in ends {
            // fcntl takes no pointers.
            checked(unsafe { libc::fcntl(end, libc::F_SETFL, libc::O_NONBLOCK) })?;
        }
        Ok(())
    }

    pub(in crate::plugin_process) fn send(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let Some(input) = &mut self.input else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        match input.write(bytes) {
            Err(error) if not_now(&error) => Ok(0),
            taken => taken,
        }
    }

    pub(in crate::plugin_process) fn close(&mut self) {
        self.input = None;
    }

    /// Whether the plugin's own process has exited. It is only looked at,
    /// never waited for, so its number and its group's stay its own for the
    /// kill. After the kill the number may name another process, and is not
    /// used.
    pub(in crate::plugin_process) fn exited(&self) -> bool {
        self.group.is_none() || has_exited(self.child.id())
    }

    /// How much the standard output holds now.
    pub(in crate::plugin_process) fn unread(&self) -> usize {
        let mut held = libc::c_int::default();
        // The descriptor is open; the call writes one int, and leaves it as
        // it is when it fails.
        unsafe { libc::ioctl(self.output.as_raw_fd(), libc::FIONREAD, &raw mut held) };
        held.cast_unsigned() as usize
    }

    /// What the standard output holds now, up to `most` bytes.
    pub(in crate::plugin_process) fn output(&mut self, most: usize) -> Output {
        look(&mut self.output, most)
    }

    pub(in crate::plugin_process) fn diagnostics(&mut self) -> Output {
        look(&mut self.diagnostics, MOST_READ)
    }

    /// The group holds the plugin, the guard where it leads the group, and
    /// what the plugin started. A kill leaves none of it.
    pub(in crate::plugin_process) fn left_running(&self) -> io::Result<usize> {
        let Some(group) = self.group.map(libc::pid_t::cast_unsigned) else {
            return Ok(0);
        };
        let own = [self.child.id(), group];
        let running = running_in_group(group)?;
        let left = running.iter().filter(|pid| !own.contains(&pid.get()));
        Ok(left.count())
    }

    pub(in crate::plugin_process) fn kill(&mut self) {
        let Some(group) = self.group.take() else {
            return;
        };
        self.input = None;
        // killpg takes no pointers. The group's leader has not been waited
        // for, so the number is still this group's.
        unsafe { libc::killpg(group, libc::SIGKILL) };
        // A plugin that left the group is killed by its own number, so the
        // wait below always ends. An error says that it has exited.
        let _ = self.child.kill();
        self.guard.reap();
        let _ = self.child.wait();
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Whether `error` says only that the pipe has nothing to give or take at
/// this moment.
fn not_now(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// Whether the child `pid`, which nothing has waited for, has exited. It
/// stays to be waited for.
fn has_exited(pid: u32) -> bool {
    let only_look = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
    // waitid writes one siginfo_t, for which all zeroes is a value, and
    // names no process in it while the child runs.
    unsafe {
        let mut found = std::mem::zeroed::<libc::siginfo_t>();
        libc::waitid(libc::P_PID, pid, &raw mut found, only_look);
        found.si_pid() != 0
    }
}

/// What `pipe` holds now, up to `most` bytes, which is at least 1, and
/// [`MOST_READ`].
fn look(pipe: &mut impl Read, most: usize) -> Output {
    let mut bytes = [u8::default(); MOST_READ];
    match pipe.read(&mut bytes[..most.min(MOST_READ)]) {
        Ok(0) => Output::Closed,
        Ok(read) => Output::Bytes(bytes[..read].to_vec()),
        Err(_) => Output::Nothing,
    }
}
