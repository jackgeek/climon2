//! Starting the daemon on Windows (#317; docs/for-humans/windows/lifecycle.md,
//! "Starting the daemon").
//!
//! One `CreateProcessW`: detached, breaking away when this process is in a
//! job, never in a new process group or console, with null standard handles,
//! in the daemon's own folder, and suspended until checked. Its readiness
//! comes back on an inheritable pipe that a one-entry handle list limits to
//! the daemon, whose handle value the daemon is given as an argument.
//! Breakaway leaves only the innermost job, so a daemon still in a job
//! afterwards is ended and refused: it would die with its host.
use super::{Deadline, Readiness};
use crate::windows::{Attributes, check, command_line, started, wide};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    path::Path,
    process::Command,
    ptr,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{FALSE, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, TRUE},
    System::{
        JobObjects::IsProcessInJob,
        Threading::{
            CREATE_BREAKAWAY_FROM_JOB, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
            CreateProcessW, DETACHED_PROCESS, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
            INFINITE, OpenProcess, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
            PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, ResumeThread, STARTF_USESTDHANDLES,
            STARTUPINFOEXW, TerminateProcess, WaitForSingleObject,
        },
    },
};

/// The exit status a daemon ended before it was ready gets.
const ABORTED: u32 = 125;

/// # Safety
/// `handle` must be the inherited readiness pipe, owned exclusively by the
/// caller and not represented by another Rust I/O owner.
pub(super) unsafe fn inherited(handle: u32) -> io::Result<File> {
    let handle = handle as usize as HANDLE;
    // Nothing the daemon starts inherits the pipe; failing here also
    // refuses a value that names no open handle. Spelled `0u32`: the
    // command starts with inheritance off, so leaving the flag set would
    // be an equivalent mutant.
    check(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0u32) })?;
    // As the caller guarantees.
    Ok(File::from(unsafe { OwnedHandle::from_raw_handle(handle) }))
}

/// Starts `command`'s program with its arguments and exactly the variables
/// set on it, which callers clear first, as `exec` does. `configure` adds the
/// readiness handle's argument, never to the eventual command's environment.
/// `started` is told just before the daemon is created.
pub(super) fn spawn(
    mut command: Command,
    configure: impl FnOnce(&mut Command, u32),
    started: impl FnOnce(&Command),
) -> io::Result<PendingDaemon> {
    let (reader, writer) = super::pipe()?;
    let writer = inheritable(writer)?;
    configure(&mut command, writer.as_raw_handle() as usize as u32);
    let in_job = in_job(current())?;
    started(&command);
    let created = create(&command, writer.as_raw_handle(), in_job);
    drop(writer);
    let (process, thread, pid) = created.map_err(|error| refused(error, in_job))?;
    let daemon = PendingDaemon {
        pid,
        process: Some(process),
        reader: Some(reader),
    };
    daemon.resume(&thread).map(|()| daemon)
}

/// A pipe; neither end is inheritable.
pub(super) fn pipe() -> io::Result<(File, File)> {
    let (reader, writer) = io::pipe()?;
    Ok((
        File::from(OwnedHandle::from(reader)),
        File::from(OwnedHandle::from(writer)),
    ))
}

/// The readiness pipe's write end, made inheritable: only the handle list
/// passes it on.
fn inheritable(writer: File) -> io::Result<File> {
    // The write end is open.
    check(unsafe {
        SetHandleInformation(
            writer.as_raw_handle(),
            HANDLE_FLAG_INHERIT,
            HANDLE_FLAG_INHERIT,
        )
    })?;
    Ok(writer)
}

fn current() -> RawHandle {
    // The pseudo-handle needs no closing.
    unsafe { GetCurrentProcess() }
}

fn in_job(process: RawHandle) -> io::Result<bool> {
    let mut result = TRUE;
    // The handle is open; the call writes one BOOL.
    check(unsafe { IsProcessInJob(process, ptr::null_mut(), &mut result) })?;
    Ok(result == TRUE)
}

/// A spawn that fails while this process is in a job is a job refusing
/// breakaway.
fn refused(error: io::Error, in_job: bool) -> io::Error {
    if in_job {
        return io::Error::other(format!(
            "the session daemon cannot leave the job this command runs in: {error}"
        ));
    }
    error
}

fn create(
    command: &Command,
    readiness: RawHandle,
    in_job: bool,
) -> io::Result<(OwnedHandle, OwnedHandle, u32)> {
    let program = Path::new(command.get_program());
    let mut line = command_line(std::iter::once(program.as_os_str()).chain(command.get_args()));
    let environment = environment(command);
    let directory = wide(program.parent().unwrap_or(program).as_os_str());
    let handles = [readiness];
    let mut attributes = Attributes::new(1)?;
    attributes.update(
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        handles.as_ptr().cast(),
        size_of_val(&handles),
    )?;
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.lpAttributeList = attributes.list();
    let mut information = PROCESS_INFORMATION::default();
    // NUL-terminated program, directory and mutable command line, a
    // double-NUL-terminated UTF-16 environment and the extended startup
    // information; the handle list holds an open inheritable handle.
    check(unsafe {
        CreateProcessW(
            wide(program.as_os_str()).as_ptr(),
            line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            TRUE,
            flags(in_job),
            environment.as_ptr().cast(),
            directory.as_ptr(),
            &startup.StartupInfo,
            &mut information,
        )
    })?;
    Ok(started(information))
}

/// Never `CREATE_NEW_PROCESS_GROUP`, which would make the command ignore
/// Ctrl+C, nor `CREATE_NEW_CONSOLE`, which can open a terminal window.
fn flags(in_job: bool) -> u32 {
    let breakaway = if in_job { CREATE_BREAKAWAY_FROM_JOB } else { 0 };
    DETACHED_PROCESS
        | CREATE_SUSPENDED
        | CREATE_UNICODE_ENVIRONMENT
        | EXTENDED_STARTUPINFO_PRESENT
        | breakaway
}

/// The variables set on `command`, as a UTF-16 block; the extra NULs end it
/// even when it is empty.
fn environment(command: &Command) -> Vec<u16> {
    let mut block = Vec::new();
    for (name, value) in command.get_envs() {
        if let Some(value) = value {
            let entry = [name, OsStr::new("="), value].join(OsStr::new(""));
            block.extend(wide(&entry));
        }
    }
    block.extend([0u16, 0u16]);
    block
}

pub(super) struct PendingDaemon {
    pid: u32,
    /// Present until the daemon is ready or aborted; dropping ends it.
    process: Option<OwnedHandle>,
    reader: Option<File>,
}

impl PendingDaemon {
    pub(super) fn id(&self) -> u32 {
        self.pid
    }

    /// Lets the suspended daemon run, unless it is still in a job.
    fn resume(&self, thread: &OwnedHandle) -> io::Result<()> {
        let process = self.process.as_ref().expect("a daemon not yet ready");
        if in_job(process.as_raw_handle())? {
            return Err(io::Error::other(
                "the session daemon cannot leave the job this command runs in",
            ));
        }
        // The thread handle is open with THREAD_SUSPEND_RESUME.
        if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// The reply, read on a thread of its own, which ends with the pipe
    /// when the daemon is ended at the deadline.
    pub(super) fn readiness(&mut self, deadline: &mut Deadline<'_>) -> io::Result<Readiness> {
        let reader = self.reader.take().expect("an unread readiness pipe");
        read_readiness(reader, deadline)
    }

    /// A ready daemon runs on: dropping its handle does not end it.
    pub(super) fn release(&mut self) {
        self.process.take();
    }

    pub(super) fn abort(&mut self) {
        if let Some(process) = self.process.take() {
            end(&process);
        }
    }
}

/// The reply read from `reader` by `deadline`, on a thread of its own: a
/// read of a pipe cannot be given a time to stop at. The thread ends when
/// the reply is read or the pipe's writers are gone.
fn read_readiness(mut reader: File, deadline: &mut Deadline<'_>) -> io::Result<Readiness> {
    let (reply, replied) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = reply.send(super::decode(&mut |bytes| reader.read_exact(bytes)));
    });
    let mut result = None;
    deadline.wait(&mut |timeout| {
        result = looked(&replied, timeout)?;
        Ok(result.is_some())
    })?;
    result.expect("a reply once the wait ends")
}

/// One look for the reply on `replied`, waiting up to `timeout`: what was
/// read, or nothing yet. A reader that ended without a reply is a timeout.
fn looked(
    replied: &Receiver<io::Result<Readiness>>,
    timeout: Duration,
) -> io::Result<Option<io::Result<Readiness>>> {
    match replied.recv_timeout(timeout) {
        Ok(readiness) => Ok(Some(readiness)),
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Err(RecvTimeoutError::Disconnected) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "daemon readiness timed out",
        )),
    }
}

/// Ends a daemon and waits until it has ended. Its session job closes with it,
/// which ends the command.
fn end(process: &OwnedHandle) {
    // The handle is open with PROCESS_TERMINATE and SYNCHRONIZE.
    unsafe {
        TerminateProcess(process.as_raw_handle(), ABORTED);
        WaitForSingleObject(process.as_raw_handle(), INFINITE);
    }
}

/// Ends the ready daemon `pid` that this process started, when the session
/// must not outlive it; a daemon already gone is left alone.
pub(super) fn stop(pid: u32) {
    // Opening by PID has no preconditions.
    let process = unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, FALSE, pid) };
    if !process.is_null() {
        // A new handle nothing else owns.
        end(&unsafe { OwnedHandle::from_raw_handle(process) });
    }
}

impl Drop for PendingDaemon {
    fn drop(&mut self) {
        self.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// The longest a test's wait for a reply that is on its way may take
    /// before the test is given up as hung.
    const GIVE_UP: Duration = Duration::from_secs(300);

    /// A pace whose clock stands still at `now`, and whose wait is one look
    /// that waits as long as it is asked.
    struct Still {
        now: Duration,
    }

    impl super::super::Pace for Still {
        fn now(&mut self) -> Duration {
            self.now
        }

        fn wait(
            &mut self,
            timeout: Duration,
            look: &mut dyn FnMut(Duration) -> io::Result<bool>,
        ) -> io::Result<bool> {
            look(timeout)
        }
    }

    /// The reply read from `reader` by the deadline `at`, the time being
    /// `now`.
    fn read_by(reader: File, at: Duration, now: Duration) -> io::Result<Readiness> {
        let mut pace = Still { now };
        let mut deadline = Deadline {
            at,
            pace: &mut pace,
        };
        read_readiness(reader, &mut deadline)
    }

    /// A reply written to the pipe is read as the daemon sent it, a
    /// reported failure with its code and message.
    #[test]
    fn a_reply_in_the_pipe_is_read() {
        let (reader, mut writer) = pipe().unwrap();
        writer.write_all(b"R").unwrap();
        let read = read_by(reader, GIVE_UP, Duration::ZERO);
        assert_eq!(read.unwrap(), Readiness::Ready);

        let (reader, mut writer) = pipe().unwrap();
        writer.write_all(b"F\0\0\0\x7e\0\0\0\x02no").unwrap();
        let read = read_by(reader, GIVE_UP, Duration::ZERO);
        let failed = Readiness::Failed {
            code: 126,
            message: "no".into(),
        };
        assert_eq!(read.unwrap(), failed);
    }

    /// A reply cut short by its writer's end is the read's failure, not a
    /// timeout.
    #[test]
    fn a_reply_cut_short_is_a_failure() {
        let (reader, mut writer) = pipe().unwrap();
        writer.write_all(b"F\0").unwrap();
        drop(writer);
        let error = read_by(reader, GIVE_UP, Duration::ZERO).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    /// With nothing to read, a passed deadline is a timeout at once: the
    /// writer stays open, so a read that waited for it would never end.
    #[test]
    fn no_reply_past_the_deadline_times_out_at_once() {
        let (reader, _writer) = pipe().unwrap();
        let error = read_by(reader, Duration::ZERO, GIVE_UP).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(error.to_string(), "daemon readiness timed out");
    }

    /// One look takes a reply that has come, tells of none yet while the
    /// reader still reads, and times out when the reader ended with none.
    #[test]
    fn a_look_takes_a_reply_tells_of_none_yet_or_times_out() {
        let (reply, replied) = mpsc::channel();
        assert!(looked(&replied, Duration::ZERO).unwrap().is_none());
        reply.send(Ok(Readiness::Ready)).unwrap();
        let taken = looked(&replied, Duration::ZERO).unwrap();
        assert_eq!(taken.unwrap().unwrap(), Readiness::Ready);
        reply.send(Err(io::Error::other("unread"))).unwrap();
        let taken = looked(&replied, Duration::ZERO).unwrap();
        assert_eq!(taken.unwrap().unwrap_err().to_string(), "unread");
        drop(reply);
        let error = looked(&replied, Duration::ZERO).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(error.to_string(), "daemon readiness timed out");
    }
}
