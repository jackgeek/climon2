//! The plugin process start that Linux and macOS share: the program run by
//! its full path with its one argument, three pipes that never make the
//! host wait, and a process group that a kill ends whole. Each system's
//! guard, if it has one, is `super::os::Guard`.
//!
//! The host's writes to a plugin that has gone fail with an error only in
//! a host that ignores `SIGPIPE`, as every Rust program does from its
//! start.
use super::{MOST_READ, ONLY_ARGUMENT, Output, os::Guard};
use crate::{
    process::unix::{before_fork, close_all_on_exec},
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
    /// its number names nothing else.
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

pub(in crate::plugin_process) fn start(program: &Path, home: &Path) -> io::Result<Process> {
    if !program.is_absolute() {
        // A bare name would be looked up on `PATH`.
        let message = "a plugin is started by its full path";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    }
    let guard = Guard::new()?;
    let mut command = command(program, home, guard.group());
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

/// `program` as a plugin is run: directly, with one argument, the host's
/// environment, `home` to work in, a pipe for each standard stream, and
/// `group` as its process group, or one of its own.
fn command(program: &Path, home: &Path, group: Option<libc::pid_t>) -> Command {
    let mut command = Command::new(program);
    command
        .arg(ONLY_ARGUMENT)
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

    pub(in crate::plugin_process) fn output(&mut self) -> Output {
        look(&mut self.output)
    }

    pub(in crate::plugin_process) fn diagnostics(&mut self) -> Output {
        look(&mut self.diagnostics)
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

fn look(pipe: &mut impl Read) -> Output {
    let mut bytes = [u8::default(); MOST_READ];
    match pipe.read(&mut bytes) {
        Ok(0) => Output::Closed,
        Ok(read) => Output::Bytes(bytes[..read].to_vec()),
        Err(_) => Output::Nothing,
    }
}
