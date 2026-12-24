//! The session's terminal on Windows (#317; ADR 0003, "Windows I/O and
//! transport"; docs/for-humans/windows/lifecycle.md, "Starting the command" and
//! "Session job and hang-up").
//!
//! The daemon hosts its command in a pseudoconsole of the pinned, bundled
//! ConPTY: `conpty.dll` loaded by full path from the daemon's own folder,
//! beside `OpenConsole.exe`. The command, resolved and quoted by
//! [`crate::command`], starts suspended with one `CreateProcessW`
//! whose attribute list holds the pseudoconsole, with handle inheritance off
//! and null standard handles, after the daemon set the session's variables in
//! its own environment and cleared any inherited "ignore Ctrl+C". It joins the
//! session job before it runs. The pseudoconsole is released at once, so its output pipe
//! breaks when the last process leaves it. The command's end is learnt from
//! the leader's process handle, never from the job.
//!
//! One thread per blocking handle: one reads the output pipe and one writes
//! the input pipe, each through a bounded channel, so a full channel behaves
//! as a full Unix PTY buffer does; and one waits for the leader's end. The
//! first and the last raise a waker, which the daemon's one wait watches
//! beside its sockets, so it sleeps until something happens (#1926;
//! `pty.output.windows.rs`). None of them can hold the daemon back: each
//! ends with what it waits for, and the process's end asks none of them.
//!
//! Ctrl+Break has no byte the pseudoconsole could turn into an event, so a
//! short-lived helper with no console of its own attaches to the leader's
//! console and generates `CTRL_BREAK_EVENT` there (#326; lifecycle.md,
//! "Ctrl+C and Ctrl+Break"). A leader joins its console only as it starts
//! up, so the helper waits for that first (#1788).
//!
//! The pseudoconsole starts its output with its own negotiation with a host
//! (#325, `WIN-08`). The output thread drops it: a session's clients, and the
//! terminal model that restores their screens, see only the command's own
//! output. The input thread answers its device attributes request first
//! (#328), because the pseudoconsole takes the first answer it reads as its
//! host's, and would otherwise take the one meant for the command.
//!
//! What the neutral interface adds on Windows, starting the command from the
//! daemon's plain values and its helpers, is `pty.start.windows.rs`.
use crate::{
    clock,
    command::Launch,
    notifier::{Notifier, Waker},
    waiting::Watch,
    windows::{Attributes, check, started, wide},
};
use climon2_core::exit::ExitStatus;
use std::{
    ffi::OsStr,
    io::{self, PipeReader, PipeWriter, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Command, Stdio},
    ptr,
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_BROKEN_PIPE, ERROR_GEN_FAILURE, FALSE, HANDLE, STATUS_CONTROL_C_EXIT, TRUE,
            WAIT_OBJECT_0,
        },
        System::{
            Console::{
                AttachConsole, COORD, CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent,
                SetConsoleCtrlHandler,
            },
            Environment::SetEnvironmentVariableW,
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
            },
            LibraryLoader::{
                GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
                LoadLibraryExW,
            },
            Threading::{
                CREATE_SUSPENDED, CreateProcessW, DETACHED_PROCESS, EXTENDED_STARTUPINFO_PRESENT,
                GetExitCodeProcess, INFINITE, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW,
                TerminateProcess, WaitForSingleObject,
            },
        },
    },
    core::BOOL,
};

/// The most output one read takes, and the most input one write queues.
const CHUNK: usize = 32 * 1024;
/// Chunks a channel holds before its writer waits (output) or input is
/// refused as `WouldBlock`.
const QUEUED: usize = 4;
/// `ConptyCreatePseudoConsole` flags: none, so the pseudoconsole neither
/// asks for the cursor position nor changes how it measures widths.
const NO_FLAGS: u32 = 0;

#[path = "pty.output.windows.rs"]
mod output;
#[path = "pty.start.windows.rs"]
mod start;
use output::Output;
pub(super) use start::{
    Allocation, Breaker, CTRL_BREAK, Startup, allocation, break_helper, exec_helper,
};

/// A read failing because the last process left the pseudoconsole
/// (`ERROR_BROKEN_PIPE`): the end of the command's output.
pub(super) fn output_ended(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_BROKEN_PIPE as i32)
}

type CreateFn = unsafe extern "system" fn(COORD, HANDLE, HANDLE, u32, *mut isize) -> i32;
type ResizeFn = unsafe extern "system" fn(isize, COORD) -> i32;
type ReleaseFn = unsafe extern "system" fn(isize) -> i32;
type CloseFn = unsafe extern "system" fn(isize);
/// What `GetProcAddress` returns for any export.
type Export = unsafe extern "system" fn() -> isize;

const EXPORTS: [&[u8]; 4] = [
    b"ConptyCreatePseudoConsole\0",
    b"ConptyResizePseudoConsole\0",
    b"ConptyReleasePseudoConsole\0",
    b"ConptyClosePseudoConsole\0",
];

/// The bundled ConPTY's pseudoconsole calls. The library is loaded once and
/// never freed.
#[derive(Clone, Copy)]
pub(super) struct ConPty {
    create: CreateFn,
    resize: ResizeFn,
    release: ReleaseFn,
    close: CloseFn,
}

impl ConPty {
    /// Loads `conpty.dll` from `folder` by full path, its own imports limited
    /// to that folder and System32. `OpenConsole.exe` must be beside it:
    /// without it `conpty.dll` would fall back silently to the inbox console
    /// host, which ADR 0007 forbids.
    pub(super) fn load(folder: &Path) -> io::Result<Self> {
        let console = folder.join("OpenConsole.exe");
        if !console.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} is missing", console.display()),
            ));
        }
        library(&folder.join("conpty.dll")).and_then(Self::exports)
    }

    fn exports(module: RawHandle) -> io::Result<Self> {
        let exports: Vec<Export> = EXPORTS
            .iter()
            .map(|name| export(module, name))
            .collect::<io::Result<_>>()?;
        let [create, resize, release, close] = <[Export; 4]>::try_from(exports)
            .unwrap_or_else(|_| unreachable!("one export per name"));
        // Each export has the documented signature of the type it becomes.
        unsafe {
            Ok(Self {
                create: std::mem::transmute::<Export, CreateFn>(create),
                resize: std::mem::transmute::<Export, ResizeFn>(resize),
                release: std::mem::transmute::<Export, ReleaseFn>(release),
                close: std::mem::transmute::<Export, CloseFn>(close),
            })
        }
    }
}

fn library(path: &Path) -> io::Result<RawHandle> {
    let path = wide(path.as_os_str());
    // The path is NUL-terminated and absolute.
    let module = unsafe {
        LoadLibraryExW(
            path.as_ptr(),
            ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(module)
}

fn export(module: RawHandle, name: &[u8]) -> io::Result<Export> {
    // `name` is a NUL-terminated export name of the loaded `module`.
    unsafe { GetProcAddress(module, name.as_ptr()) }.ok_or_else(io::Error::last_os_error)
}

/// A pseudoconsole and the session job, ready for the command.
pub(super) struct Opened {
    console: Console,
    input: PipeWriter,
    output: PipeReader,
}

/// Creates the session job, which allows breakaway, so a nested `c2 exec`
/// can start its own daemon outside it, and kills whatever is left in it
/// when its last handle closes; never `SILENT_BREAKAWAY_OK`. Then the
/// pseudoconsole, `rows` by `cols`.
pub(super) fn open(conpty: ConPty, rows: u16, cols: u16) -> io::Result<Opened> {
    let job = session_job()?;
    let ((console_input, input), (output, console_output)) = pipes()?;
    let mut handle = isize::default();
    // Both pipe ends are open; the pseudoconsole keeps its own copies, so
    // ours close when this returns. The call writes one HPCON.
    hresult(unsafe {
        (conpty.create)(
            size(rows, cols),
            console_input.as_raw_handle(),
            console_output.as_raw_handle(),
            NO_FLAGS,
            &mut handle,
        )
    })?;
    Ok(Opened {
        console: Console {
            conpty,
            handle: Some(handle),
            job,
        },
        input,
        output,
    })
}

/// The pseudoconsole's input pipe, then its output pipe.
type Pipes = ((PipeReader, PipeWriter), (PipeReader, PipeWriter));

fn pipes() -> io::Result<Pipes> {
    Ok((io::pipe()?, io::pipe()?))
}

fn session_job() -> io::Result<OwnedHandle> {
    // An anonymous job with default security.
    let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // `raw` is a new job handle that nothing else owns.
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // The call reads one JOBOBJECT_EXTENDED_LIMIT_INFORMATION of the size given.
    check(unsafe {
        SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    })?;
    Ok(job)
}

impl Opened {
    /// Starts `launch` with one `CreateProcessW` in `cwd`, on the
    /// pseudoconsole and in the session job from its first instruction, then
    /// releases the pseudoconsole. `environment` is set in this process's own
    /// environment first, which the command inherits.
    pub(super) fn start(
        self,
        launch: &Launch,
        cwd: &Path,
        environment: &[(&str, &str)],
    ) -> io::Result<Hosted> {
        prepare(environment)?;
        let (leader, pid) = self.console.spawn(launch, cwd)?;
        self.console.release()?;
        Hosted::new(self, leader, pid)
    }
}

/// Sets the session's variables in this process, then clears any "ignore
/// Ctrl+C" this process inherited, which the command would inherit in turn.
/// A process without a console may still clear it.
fn prepare(environment: &[(&str, &str)]) -> io::Result<()> {
    for (name, value) in environment {
        let (name, value) = (wide(OsStr::new(name)), wide(OsStr::new(value)));
        // Both strings are NUL-terminated.
        check(unsafe { SetEnvironmentVariableW(name.as_ptr(), value.as_ptr()) })?;
    }
    // Clearing the flag reads nothing.
    check(unsafe { SetConsoleCtrlHandler(None, FALSE) })
}

/// The pseudoconsole, until closed, and the session job.
struct Console {
    conpty: ConPty,
    handle: Option<isize>,
    job: OwnedHandle,
}

impl Console {
    /// Handle inheritance is off and there is no handle list (Windows refuses
    /// an empty one); null standard handles make the command take the
    /// pseudoconsole's. The command starts suspended and joins the session
    /// job before it runs: Windows refuses to start a Microsoft Store app
    /// with the job in its attribute list (#393). A command that cannot join
    /// the job is ended before it runs.
    fn spawn(&self, launch: &Launch, cwd: &Path) -> io::Result<(OwnedHandle, u32)> {
        let mut attributes = self.attributes()?;
        let (process, thread, pid) = create(&mut attributes, launch, cwd)?;
        self.enter(&process, &thread)?;
        Ok((process, pid))
    }

    /// The start attributes: this pseudoconsole, and nothing else.
    fn attributes(&self) -> io::Result<Attributes> {
        let console = self.handle.unwrap_or_default();
        let mut attributes = Attributes::new(1)?;
        // This attribute's value is the HPCON itself, not a pointer to it.
        attributes.update(
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
            console as *const std::ffi::c_void,
            size_of::<isize>(),
        )?;
        Ok(attributes)
    }

    /// Joins the session job, or ends the process before it runs anything.
    fn enter(&self, process: &OwnedHandle, thread: &OwnedHandle) -> io::Result<()> {
        self.join(process, thread).inspect_err(|_| {
            // The handle has every access; the process has run nothing.
            unsafe { TerminateProcess(process.as_raw_handle(), STATUS_CONTROL_C_EXIT as u32) };
        })
    }

    /// Puts the suspended `process` in the session job, then lets `thread`,
    /// its first, run.
    fn join(&self, process: &OwnedHandle, thread: &OwnedHandle) -> io::Result<()> {
        // Both handles are open with every access.
        check(unsafe {
            AssignProcessToJobObject(self.job.as_raw_handle(), process.as_raw_handle())
        })?;
        // As above.
        if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn release(&self) -> io::Result<()> {
        let handle = self.handle.unwrap_or_default();
        // The pseudoconsole is open until `close`.
        hresult(unsafe { (self.conpty.release)(handle) })
    }

    /// A closed pseudoconsole has nothing left to resize.
    fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        self.handle.map_or(Ok(()), |handle| {
            // As in `release`.
            hresult(unsafe { (self.conpty.resize)(handle, size(rows, cols)) })
        })
    }

    /// Every process on the pseudoconsole gets `CTRL_CLOSE_EVENT`.
    fn close(&mut self) {
        if let Some(handle) = self.handle.take() {
            // As in `release`; the handle is not used again.
            unsafe { (self.conpty.close)(handle) }
        }
    }

    fn terminate(&self) -> io::Result<()> {
        // The job handle is open.
        check(unsafe { TerminateJobObject(self.job.as_raw_handle(), STATUS_CONTROL_C_EXIT as u32) })
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.close();
    }
}

fn create(
    attributes: &mut Attributes,
    launch: &Launch,
    cwd: &Path,
) -> io::Result<(OwnedHandle, OwnedHandle, u32)> {
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.lpAttributeList = attributes.list();
    let mut line = launch.native().line();
    let directory = wide(cwd.as_os_str());
    let mut information = PROCESS_INFORMATION::default();
    // A NUL-terminated application path, a mutable NUL-terminated command
    // line, a NUL-terminated directory, the inherited environment and the
    // extended startup information.
    check(unsafe {
        CreateProcessW(
            launch.native().application().as_ptr(),
            line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            FALSE,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED,
            ptr::null(),
            directory.as_ptr(),
            &startup.StartupInfo,
            &mut information,
        )
    })?;
    Ok(started(information))
}

/// The command running in the pseudoconsole.
pub(super) struct Hosted {
    console: Console,
    leader: OwnedHandle,
    pid: u32,
    output: Output,
    input: SyncSender<Vec<u8>>,
}

impl Hosted {
    fn new(opened: Opened, leader: OwnedHandle, pid: u32) -> io::Result<Self> {
        let waker = Arc::new(Notifier::waker()?);
        announce_end(leader.try_clone()?, Arc::clone(&waker));
        let (input, queued) = mpsc::sync_channel(QUEUED);
        let mut sink = opened.input;
        std::thread::spawn(move || pump_input(&mut sink, &queued));
        Ok(Self {
            console: opened.console,
            leader,
            pid,
            output: Output::pumped(opened.output, waker),
            input,
        })
    }

    /// The leader: the process started with the command.
    pub(super) fn pid(&self) -> u32 {
        self.pid
    }

    /// Queues at most one chunk of `bytes` for the command's input; a full
    /// queue is `WouldBlock`, and input after the pseudoconsole ended is a
    /// broken pipe.
    pub(super) fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        let count = bytes.len().min(CHUNK);
        match self.input.try_send(bytes[..count].to_vec()) {
            Ok(()) => Ok(count),
            Err(TrySendError::Full(_)) => Err(io::ErrorKind::WouldBlock.into()),
            Err(TrySendError::Disconnected(_)) => {
                Err(io::Error::from_raw_os_error(ERROR_BROKEN_PIPE as i32))
            }
        }
    }

    /// Output already read from the pseudoconsole; `WouldBlock` when there is
    /// none yet, and a broken pipe (see [`output_ended`]) once it ended.
    pub(super) fn read(&self, bytes: &mut [u8]) -> io::Result<usize> {
        self.output.read(bytes)
    }

    /// Waits at most `timeout` for output, or its end, without taking it, for
    /// the leader's end, or for any of `others`, which are sockets.
    pub(super) fn wait_readable<'a>(&'a self, others: Vec<Watch<'a>>, timeout: Duration) -> bool {
        self.wait(others, timeout);
        true
    }

    /// As [`Self::wait_readable`], which only says that it waited.
    pub(super) fn wait<'a>(&'a self, others: Vec<Watch<'a>>, timeout: Duration) {
        self.output.wait(others, timeout);
    }

    pub(super) fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        self.console.resize(rows, cols)
    }

    /// Gives the leader's console Ctrl+Break: starts `helper`, given the
    /// leader's PID, to call [`break_console`] with it. The helper starts
    /// detached, so with no console of its own to leave, and is not waited
    /// for.
    pub(super) fn send_break(&self, helper: &mut Command) -> io::Result<()> {
        helper
            .arg(self.pid.to_string())
            .creation_flags(DETACHED_PROCESS)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
    }

    /// The leader's exit status, in full, once it has exited.
    pub(super) fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
        // The handle is open with SYNCHRONIZE; a zero timeout only looks.
        if unsafe { WaitForSingleObject(self.leader.as_raw_handle(), 0u32) } != WAIT_OBJECT_0 {
            return Ok(None);
        }
        exit_code(&self.leader).map(|code| Some(ExitStatus::Command(code)))
    }

    /// Hang-up's first step: closing the pseudoconsole. Nothing reads its
    /// output after this, so the output thread drops it from now on: a
    /// program that writes as it ends on the close, as vim does, would
    /// otherwise block until the job ends it.
    pub(super) fn close(&mut self) {
        self.output.discard();
        self.console.close();
    }

    /// Hang-up's last steps, after the grace: ends whatever is left in the
    /// session job with `STATUS_CONTROL_C_EXIT`, then the leader's status as
    /// it stands.
    pub(super) fn end_hangup(&mut self) -> io::Result<ExitStatus> {
        self.finish()?;
        // The job has ended the leader.
        await_end(&self.leader);
        exit_code(&self.leader).map(ExitStatus::Command)
    }

    /// After the leader exited: closes the pseudoconsole and ends whatever is
    /// left in the session job.
    pub(super) fn finish(&mut self) -> io::Result<()> {
        self.close();
        self.console.terminate()
    }
}

/// Raises `waker` once `leader` has ended, from a thread of its own. The
/// thread ends then, and the leader ends no later than the session job does,
/// which closes with [`Hosted`].
fn announce_end(leader: OwnedHandle, waker: Arc<Waker>) {
    std::thread::spawn(move || {
        await_end(&leader);
        waker.raise();
    });
}

/// Waits until `process` has ended.
fn await_end(process: &OwnedHandle) {
    // The handle is open with SYNCHRONIZE.
    unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) };
}

/// The helper's work: attaches this process, which has no console, to
/// `leader`'s, ignores Ctrl+Break itself, and generates it for every process
/// on that console.
pub(super) fn break_console(leader: u32) -> io::Result<()> {
    break_once_joined(leader, || ())
}

/// [`break_console`], calling `not_yet` each time it finds that `leader` has
/// still to join its console.
fn break_once_joined(leader: u32, not_yet: impl FnMut()) -> io::Result<()> {
    attach(leader, not_yet)?;
    // SAFETY (each): plain console calls; the handler lives as long as the
    // process.
    check(unsafe { SetConsoleCtrlHandler(Some(handled), TRUE) })?;
    check(unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0) })
}

/// Attaches this process to `leader`'s console once `leader` is on it. A
/// process joins its console as it starts up, and until then attaching to it
/// is `ERROR_GEN_FAILURE`; nothing announces the moment, so this looks again
/// until then (#1788). It needs no limit: a leader that has no console, or
/// that ended, joined or not, is another error, and final.
fn attach(leader: u32, mut not_yet: impl FnMut()) -> io::Result<()> {
    // SAFETY: a plain console call.
    while let Err(error) = check(unsafe { AttachConsole(leader) }) {
        if error.raw_os_error() != Some(ERROR_GEN_FAILURE as i32) {
            return Err(error);
        }
        not_yet();
        clock::rest(LOOK_AGAIN);
    }
    Ok(())
}

/// The pause before the helper looks again whether the leader has joined its
/// console.
const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// A handler routine that handles every event, so the helper outlives its
/// own Ctrl+Break.
unsafe extern "system" fn handled(_event: u32) -> BOOL {
    TRUE
}

fn exit_code(process: &OwnedHandle) -> io::Result<u32> {
    let mut code = u32::default();
    // The handle is open with PROCESS_QUERY_LIMITED_INFORMATION.
    check(unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) })?;
    Ok(code)
}

/// The answer to the negotiation's device attributes request, the first thing
/// the input thread writes. The pseudoconsole takes the first answer it reads
/// as its host's; without this one it would take the answer to the command's
/// own first request, which the command would then never get. It is the
/// answer the session's terminal model gives a command.
const DEVICE_ATTRIBUTES: &[u8] = b"\x1b[?6c";

/// The input thread: writes each queued chunk until the queue closes or the
/// pseudoconsole stops reading.
fn pump_input(sink: &mut PipeWriter, queued: &Receiver<Vec<u8>>) {
    for bytes in std::iter::once(DEVICE_ATTRIBUTES.to_vec()).chain(queued) {
        if sink.write_all(&bytes).is_err() {
            return;
        }
    }
}

fn size(rows: u16, cols: u16) -> COORD {
    COORD {
        X: cols as i16,
        Y: rows as i16,
    }
}

fn hresult(result: i32) -> io::Result<()> {
    if result < 0 {
        return Err(io::Error::other(format!("HRESULT {:#010x}", result as u32)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_test_term::give_up;
    use std::{ffi::OsString, os::windows::process::CommandExt, process::Child};
    use windows_sys::Win32::{
        Foundation::STILL_ACTIVE,
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };

    #[test]
    fn only_a_broken_pipe_ends_the_output() {
        assert!(output_ended(&io::Error::from_raw_os_error(
            ERROR_BROKEN_PIPE as i32
        )));
        assert!(!output_ended(&io::ErrorKind::WouldBlock.into()));
        assert!(!output_ended(&io::Error::from_raw_os_error(
            ERROR_BROKEN_PIPE as i32 + 1
        )));
    }

    #[test]
    fn a_negative_hresult_fails() {
        assert!(hresult(0).is_ok());
        assert!(hresult(1).is_ok());
        assert_eq!(
            hresult(-2147024894).unwrap_err().to_string(),
            "HRESULT 0x80070002"
        );
    }

    /// Set when the test binary runs as the Ctrl+Break helper, as the daemon
    /// runs itself.
    const BREAK_HELPER: &str = "CLIMON2_PTY_BREAK_HELPER";
    /// Names a file the helper writes each time it finds its leader not on
    /// its console yet.
    const NOT_YET: &str = "CLIMON2_PTY_BREAK_NOT_YET";
    /// The test that is the helper's role.
    const HELPER_TEST: &str = "pty::windows::tests::the_break_helper";

    /// The helper's role, when [`BREAK_HELPER`] is set: [`break_helper`] for
    /// the leader its last argument names, which must exit 0, then a wait for that leader's end, by
    /// which time the Ctrl+Break has reached this process too.
    #[test]
    fn the_break_helper() {
        if std::env::var_os(BREAK_HELPER).is_none() {
            return;
        }
        let named = std::env::args_os().next_back().unwrap();
        let leader: u32 = named.to_str().unwrap().parse().unwrap();
        if let Some(file) = std::env::var_os(NOT_YET) {
            let broken = break_once_joined(leader, || std::fs::write(&file, "").unwrap());
            // The daemon's helper's statuses, neither of them a panic's.
            std::process::exit(broken.map_or(125, |()| 0));
        }
        // As the daemon's helper does: 0 once the event was generated.
        assert_eq!(break_helper(&[named]), 0);
        // Opening by PID has no preconditions; the handle keeps the PID ours.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, leader) };
        assert!(!raw.is_null(), "{}", io::Error::last_os_error());
        // `raw` is a new process handle that nothing else owns.
        let process = unsafe { OwnedHandle::from_raw_handle(raw) };
        give_up::wait_for("the leader's end", || {
            (exit_code(&process).unwrap() != STILL_ACTIVE as u32).then_some(())
        });
    }

    /// This test binary in the helper's role, still to be given the leader.
    fn helper() -> Command {
        let mut helper = Command::new(std::env::current_exe().unwrap());
        helper.args(["--exact", HELPER_TEST]).env(BREAK_HELPER, "1");
        helper
    }

    /// `argv`, resolved as the daemon resolves a session's command, started in
    /// a pseudoconsole of the pinned ConPTY.
    fn started(argv: &[&str], cwd: &Path) -> io::Result<Hosted> {
        let folder = climon2_test_term::ConPty::pinned().unwrap().folder();
        let arguments: Vec<OsString> = argv[1..].iter().map(OsString::from).collect();
        let launch = crate::command::launch(OsStr::new(argv[0]), &arguments, cwd).unwrap();
        open(ConPty::load(folder).unwrap(), 24, 80)?.start(&launch, cwd, &[])
    }

    /// Windows' own `timeout`, which keeps the default handler, so Ctrl+Break
    /// ends it. It waits its longest, over a day, so it cannot end by itself
    /// first (#1760). It is named by its full path: a `PATH` from Git Bash, as
    /// on the own Windows runner, finds GNU `timeout` first, which refuses
    /// `/t` and ends at once.
    fn timeout() -> [String; 3] {
        let system = std::env::var("SystemRoot").unwrap();
        [
            format!(r"{system}\System32\timeout.exe"),
            "/t".into(),
            "99999".into(),
        ]
    }

    /// [`timeout`], just started: it may still have to join its console.
    fn new_leader() -> Hosted {
        let argv = timeout();
        started(&argv.each_ref().map(String::as_str), &std::env::temp_dir()).unwrap()
    }

    /// [`timeout`] on its console: it has written its countdown. The countdown
    /// is known by its number, which no display language changes and which
    /// starts with 999 for its first quarter hour, however late the
    /// pseudoconsole first paints it; a wait that gives up shows what the
    /// leader wrote and whether it ended.
    fn waiting_leader() -> Hosted {
        let hosted = new_leader();
        let mut shown = Vec::new();
        give_up::until(|gave_up| {
            let mut bytes = [0u8; 512];
            while let Ok(read @ 1..) = hosted.read(&mut bytes) {
                shown.extend_from_slice(&bytes[..read]);
            }
            let text = String::from_utf8_lossy(&shown);
            let counting = text.contains("999").then_some(());
            assert!(
                counting.is_some() || !gave_up,
                "gave up waiting for the leader's countdown; it wrote {text:?} and its \
                 status is {:?}",
                hosted.try_wait()
            );
            counting
        });
        hosted
    }

    /// The leader's exit status, once it has exited.
    fn ended(hosted: &Hosted) -> ExitStatus {
        give_up::wait_for("the leader's end", || hosted.try_wait().unwrap())
    }

    /// #326: `send_break` starts the helper, detached and given the leader's
    /// PID, and its Ctrl+Break ends a program that keeps the default handler,
    /// however soon after its start it is sent (#1788).
    #[test]
    fn send_break_gives_the_leaders_console_ctrl_break() {
        let hosted = new_leader();
        hosted.send_break(&mut helper()).unwrap();
        assert_eq!(
            ended(&hosted),
            ExitStatus::Command(STATUS_CONTROL_C_EXIT as u32)
        );
    }

    /// #326: a helper with no console of its own gives the leader's console
    /// Ctrl+Break, and handles its own, so it ends as it chooses.
    #[test]
    fn break_console_breaks_the_leaders_console_and_the_helper_survives() {
        let hosted = waiting_leader();
        let status = detached(&mut helper(), hosted.pid()).wait().unwrap();
        assert!(status.success(), "{status:?}");
        assert_eq!(
            ended(&hosted),
            ExitStatus::Command(STATUS_CONTROL_C_EXIT as u32)
        );
    }

    /// `helper` given `leader`, started as `send_break` starts it, but kept.
    fn detached(helper: &mut Command, leader: u32) -> Child {
        helper
            .arg(leader.to_string())
            .creation_flags(DETACHED_PROCESS)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }

    /// A leader that has run nothing yet, so it is not on its console, and
    /// the helper breaking it, which has found that out and is waiting.
    struct Early {
        hosted: Hosted,
        process: OwnedHandle,
        thread: OwnedHandle,
        helper: Child,
        /// Holds the file the helper writes at each look.
        _folder: tempfile::TempDir,
    }

    impl Early {
        /// The helper's exit status, once it has exited.
        fn helped(&mut self) -> Option<i32> {
            let status = give_up::wait_for("the helper's end", || self.helper.try_wait().unwrap());
            status.code()
        }
    }

    /// [`timeout`] suspended as the product creates it, with the helper
    /// started on it. Fails if the helper ends rather than waits.
    fn broken_early() -> Early {
        let argv = timeout();
        let arguments: Vec<OsString> = argv[1..].iter().map(OsString::from).collect();
        let cwd = std::env::temp_dir();
        let launch = crate::command::launch(OsStr::new(&argv[0]), &arguments, &cwd).unwrap();
        let conpty = ConPty::load(climon2_test_term::ConPty::pinned().unwrap().folder()).unwrap();
        let opened = open(conpty, 24, 80).unwrap();
        prepare(&[]).unwrap();
        let mut attributes = opened.console.attributes().unwrap();
        let (process, thread, pid) = create(&mut attributes, &launch, &cwd).unwrap();
        opened.console.release().unwrap();
        let hosted = Hosted::new(opened, process.try_clone().unwrap(), pid).unwrap();

        let folder = tempfile::tempdir().unwrap();
        let not_yet = folder.path().join("not-yet");
        let mut helper = detached(helper().env(NOT_YET, &not_yet), pid);
        give_up::wait_for("the helper to find the leader not on its console", || {
            let ended = helper.try_wait().unwrap();
            assert_eq!(ended, None, "the helper ended before the leader had run");
            not_yet.exists().then_some(())
        });
        Early {
            hosted,
            process,
            thread,
            helper,
            _folder: folder,
        }
    }

    /// #1788: a break sent before the leader joins its console waits for it,
    /// then ends it.
    #[test]
    fn a_break_before_the_leader_joins_its_console_reaches_it() {
        let mut early = broken_early();
        let console = &early.hosted.console;
        console.enter(&early.process, &early.thread).unwrap();
        assert_eq!(early.helped(), Some(0));
        assert_eq!(
            ended(&early.hosted),
            ExitStatus::Command(STATUS_CONTROL_C_EXIT as u32)
        );
    }

    /// #1788: the helper does not outlive a leader that ends without ever
    /// joining its console, and reports the break as not given.
    #[test]
    fn a_break_ends_with_a_leader_that_never_joins_its_console() {
        let mut early = broken_early();
        // The handle has every access; the process has run nothing.
        check(unsafe { TerminateProcess(early.process.as_raw_handle(), 1) }).unwrap();
        assert_eq!(early.helped(), Some(125));
    }

    /// `WIN-11` (#322): `CreateProcessW` refuses a working directory over 260
    /// characters, so the command does not start.
    #[test]
    fn a_working_directory_over_260_characters_fails_to_start() {
        let folder = tempfile::tempdir().unwrap();
        let mut long = folder.path().to_path_buf();
        while long.as_os_str().len() <= 260 {
            long.push("a-folder-name-of-forty-characters-------");
        }
        let mut verbatim = OsString::from(r"\\?\");
        verbatim.push(&long);
        std::fs::create_dir_all(&verbatim).unwrap();
        let start = started(&["cmd", "/d", "/c", "exit"], &long);
        let _ = std::fs::remove_dir_all(&verbatim);
        assert!(start.is_err());
    }
}
