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
//! as a full Unix PTY buffer does.
//!
//! Ctrl+Break has no byte the pseudoconsole could turn into an event, so a
//! short-lived helper with no console of its own attaches to the leader's
//! console and generates `CTRL_BREAK_EVENT` there (#326; lifecycle.md,
//! "Ctrl+C and Ctrl+Break").
//!
//! The pseudoconsole starts its output with its own negotiation with a host
//! (#325, `WIN-08`). The output thread drops it: a session's clients, and the
//! terminal model that restores their screens, see only the command's own
//! output. The input thread answers its device attributes request first
//! (#328), because the pseudoconsole takes the first answer it reads as its
//! host's, and would otherwise take the one meant for the command.
use crate::command::Launch;
use std::{
    cell::RefCell,
    ffi::OsStr,
    io::{self, PipeReader, PipeWriter, Write},
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
        process::CommandExt,
    },
    path::Path,
    process::{Command, Stdio},
    ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::{
            ERROR_BROKEN_PIPE, FALSE, HANDLE, STATUS_CONTROL_C_EXIT, TRUE, WAIT_OBJECT_0,
        },
        Storage::FileSystem::ReadFile,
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
                CREATE_SUSPENDED, CreateProcessW, DETACHED_PROCESS, DeleteProcThreadAttributeList,
                EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE,
                InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION, ResumeThread,
                STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
                WaitForSingleObject,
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
pub struct ConPty {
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
    pub fn load(folder: &Path) -> io::Result<Self> {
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
pub struct Opened {
    console: Console,
    input: PipeWriter,
    output: PipeReader,
}

/// Creates the session job, which allows breakaway, so a nested `c2 exec`
/// can start its own daemon outside it, and kills whatever is left in it
/// when its last handle closes; never `SILENT_BREAKAWAY_OK`. Then the
/// pseudoconsole, `rows` by `cols`.
pub fn open(conpty: ConPty, rows: u16, cols: u16) -> io::Result<Opened> {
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
    pub fn start(
        self,
        launch: &Launch,
        cwd: &Path,
        environment: &[(&str, &str)],
    ) -> io::Result<Hosted> {
        prepare(environment)?;
        let (leader, pid) = self.console.spawn(launch, cwd)?;
        self.console.release()?;
        Ok(Hosted::new(self, leader, pid))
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

/// The new process's handle, its first thread's and its PID.
pub(crate) fn started(information: PROCESS_INFORMATION) -> (OwnedHandle, OwnedHandle, u32) {
    // Both handles are new and owned by nothing else.
    unsafe {
        (
            OwnedHandle::from_raw_handle(information.hProcess),
            OwnedHandle::from_raw_handle(information.hThread),
            information.dwProcessId,
        )
    }
}

/// The command running in the pseudoconsole.
pub struct Hosted {
    console: Console,
    leader: OwnedHandle,
    pid: u32,
    output: Output,
    input: SyncSender<Vec<u8>>,
}

impl Hosted {
    fn new(opened: Opened, leader: OwnedHandle, pid: u32) -> Self {
        let (chunks, output) = mpsc::sync_channel(QUEUED);
        let source = opened.output;
        let discarding = Arc::new(AtomicBool::new(false));
        let dropping = Arc::clone(&discarding);
        std::thread::spawn(move || pump_output(&source, &chunks, &dropping));
        let (input, queued) = mpsc::sync_channel(QUEUED);
        let mut sink = opened.input;
        std::thread::spawn(move || pump_input(&mut sink, &queued));
        Self {
            console: opened.console,
            leader,
            pid,
            output: Output {
                chunks: output,
                pending: RefCell::default(),
                discarding,
            },
            input,
        }
    }

    /// The leader: the process started with the command.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Queues at most one chunk of `bytes` for the command's input; a full
    /// queue is `WouldBlock`, and input after the pseudoconsole ended is a
    /// broken pipe.
    pub fn write(&self, bytes: &[u8]) -> io::Result<usize> {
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
    pub fn read(&self, bytes: &mut [u8]) -> io::Result<usize> {
        self.output.read(bytes)
    }

    /// Waits at most `timeout` for output, or its end, without taking it.
    pub fn wait_readable(&self, timeout: Duration) {
        self.output.wait(timeout);
    }

    pub fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        self.console.resize(rows, cols)
    }

    /// Gives the leader's console Ctrl+Break: starts `helper`, given the
    /// leader's PID, to call [`break_console`] with it. The helper starts
    /// detached, so with no console of its own to leave, and is not waited
    /// for.
    pub fn send_break(&self, helper: &mut Command) -> io::Result<()> {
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
    pub fn try_wait(&self) -> io::Result<Option<u32>> {
        // The handle is open with SYNCHRONIZE; a zero timeout only looks.
        if unsafe { WaitForSingleObject(self.leader.as_raw_handle(), 0u32) } != WAIT_OBJECT_0 {
            return Ok(None);
        }
        exit_code(&self.leader).map(Some)
    }

    /// Hang-up's first step: closing the pseudoconsole. Nothing reads its
    /// output after this, so the output thread drops it from now on: a
    /// program that writes as it ends on the close, as vim does, would
    /// otherwise block until the job ends it.
    pub fn close(&mut self) {
        self.output.discard();
        self.console.close();
    }

    /// Hang-up's last steps, after the grace: ends whatever is left in the
    /// session job with `STATUS_CONTROL_C_EXIT`, then the leader's status as
    /// it stands.
    pub fn end(&mut self) -> io::Result<u32> {
        self.finish()?;
        // The handle is open with SYNCHRONIZE; the job has ended the leader.
        unsafe { WaitForSingleObject(self.leader.as_raw_handle(), INFINITE) };
        exit_code(&self.leader)
    }

    /// After the leader exited: closes the pseudoconsole and ends whatever is
    /// left in the session job.
    pub fn finish(&mut self) -> io::Result<()> {
        self.close();
        self.console.terminate()
    }
}

/// The helper's work: attaches this process, which has no console, to
/// `leader`'s, ignores Ctrl+Break itself, and generates it for every process
/// on that console.
pub fn break_console(leader: u32) -> io::Result<()> {
    // SAFETY (each): plain console calls; the handler lives as long as the
    // process.
    check(unsafe { AttachConsole(leader) })?;
    check(unsafe { SetConsoleCtrlHandler(Some(handled), TRUE) })?;
    check(unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, 0) })
}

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

/// The output thread: forwards each read, the last being the error that
/// ended the output, until that or until nothing receives; once
/// `discarding`, it drops each read until the output ends.
fn pump_output(
    source: &PipeReader,
    chunks: &SyncSender<io::Result<Vec<u8>>>,
    discarding: &AtomicBool,
) {
    let mut buffer = vec![u8::default(); CHUNK];
    let mut start_up = StartUp::default();
    while forward(
        read(source, &mut buffer).map(|count| start_up.filter(&buffer[..count])),
        chunks,
        discarding,
    )
    .is_some()
    {}
}

/// The sequences a pseudoconsole starts its output with: it asks its host
/// for the window position report and the device attributes, and turns on
/// focus reporting and win32-input-mode.
const NEGOTIATION: [&[u8]; 4] = [b"\x1b[1t", b"\x1b[c", b"\x1b[?1004h", b"\x1b[?9001h"];

/// The answer to the negotiation's device attributes request, the first thing
/// the input thread writes. The pseudoconsole takes the first answer it reads
/// as its host's; without this one it would take the answer to the command's
/// own first request, which the command would then never get. It is the
/// answer the session's terminal model gives a command.
const DEVICE_ATTRIBUTES: &[u8] = b"\x1b[?6c";

/// Drops the negotiation from the start of the output. Output that may
/// still be the start of a negotiation sequence is held for the next read;
/// from the first other byte on, everything passes unchanged.
#[derive(Default)]
struct StartUp {
    /// Output held while it may still be the start of a sequence.
    held: Vec<u8>,
    /// Whether the command's own output began.
    began: bool,
}

impl StartUp {
    fn filter(&mut self, read: &[u8]) -> Vec<u8> {
        if self.began {
            return read.to_vec();
        }
        let output = [self.held.as_slice(), read].concat();
        let rest = after_negotiation(&output);
        if NEGOTIATION
            .iter()
            .any(|sequence| sequence.starts_with(rest))
        {
            self.held = rest.to_vec();
            return Vec::new();
        }
        self.began = true;
        rest.to_vec()
    }
}

/// `output` after the whole negotiation sequences it starts with.
fn after_negotiation(output: &[u8]) -> &[u8] {
    NEGOTIATION
        .iter()
        .find_map(|sequence| output.strip_prefix(*sequence))
        .map_or(output, after_negotiation)
}

/// Sends `chunk`, or drops it once `discarding`; `None` once nothing
/// receives or the chunk was the error that ended the output.
fn forward(
    chunk: io::Result<Vec<u8>>,
    chunks: &SyncSender<io::Result<Vec<u8>>>,
    discarding: &AtomicBool,
) -> Option<()> {
    if discarding.load(Ordering::Relaxed) {
        return chunk.ok().map(drop);
    }
    let more = chunk.is_ok();
    chunks.send(chunk).ok().filter(|()| more)
}

/// Reads with `ReadFile` itself: std reports a broken pipe as end of file.
fn read(source: &PipeReader, buffer: &mut [u8]) -> io::Result<usize> {
    let mut count = u32::default();
    // The buffer holds its length in bytes; the read is synchronous.
    check(unsafe {
        ReadFile(
            source.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            &mut count,
            ptr::null_mut(),
        )
    })?;
    Ok(count as usize)
}

/// The input thread: writes each queued chunk until the queue closes or the
/// pseudoconsole stops reading.
fn pump_input(sink: &mut PipeWriter, queued: &Receiver<Vec<u8>>) {
    for bytes in std::iter::once(DEVICE_ATTRIBUTES.to_vec()).chain(queued) {
        if sink.write_all(&bytes).is_err() {
            return;
        }
    }
}

/// The output side, used by one thread: the chunk being read from, and the
/// raw error that ended the output.
struct Output {
    chunks: Receiver<io::Result<Vec<u8>>>,
    pending: RefCell<Pending>,
    /// Set once nothing reads the output any more.
    discarding: Arc<AtomicBool>,
}

impl Output {
    fn read(&self, bytes: &mut [u8]) -> io::Result<usize> {
        let mut pending = self.pending.borrow_mut();
        if pending.bytes.is_empty() {
            pending.receive(self.chunks.try_recv().ok());
        }
        pending.read(bytes)
    }

    fn wait(&self, timeout: Duration) {
        self.wait_on(timeout, &System);
    }

    /// Once discarding, only passes `timeout` on `clock`: no output will come.
    fn wait_on(&self, timeout: Duration, clock: &impl Pause) {
        if self.discarding.load(Ordering::Relaxed) {
            return clock.pause(timeout);
        }
        let mut pending = self.pending.borrow_mut();
        if pending.bytes.is_empty() {
            pending.receive(self.chunks.recv_timeout(timeout).ok());
        }
    }

    /// Makes the output thread drop what it reads, and empties the queue so
    /// an output thread waiting for room goes on.
    fn discard(&self) {
        self.discarding.store(true, Ordering::Relaxed);
        while self.chunks.try_recv().is_ok() {}
    }
}

/// What a wait for output passes its time on once no output will come:
/// [`System`], or a test's own.
trait Pause {
    fn pause(&self, timeout: Duration);
}

/// The system's clock.
struct System;

impl Pause for System {
    fn pause(&self, timeout: Duration) {
        std::thread::sleep(timeout);
    }
}

#[derive(Default)]
struct Pending {
    bytes: Vec<u8>,
    ended: Option<i32>,
}

impl Pending {
    fn receive(&mut self, chunk: Option<io::Result<Vec<u8>>>) {
        match chunk {
            Some(Ok(bytes)) => self.bytes = bytes,
            Some(Err(error)) => self.ended = error.raw_os_error(),
            None => {}
        }
    }

    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if self.bytes.is_empty() {
            return Err(self.ended.map_or_else(
                || io::ErrorKind::WouldBlock.into(),
                io::Error::from_raw_os_error,
            ));
        }
        let count = bytes.len().min(self.bytes.len());
        bytes[..count].copy_from_slice(&self.bytes[..count]);
        self.bytes.drain(..count);
        Ok(count)
    }
}

/// A process thread attribute list of a fixed number of attributes.
pub(crate) struct Attributes {
    buffer: Vec<u64>,
}

impl Attributes {
    pub(crate) fn new(count: u32) -> io::Result<Self> {
        let mut size = usize::default();
        // Asks for the size only; this call fails by design.
        unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), count, 0u32, &mut size) };
        let mut attributes = Self {
            buffer: vec![u64::default(); size.div_ceil(8)],
        };
        // The buffer holds `size` bytes, aligned for the list.
        check(unsafe {
            InitializeProcThreadAttributeList(attributes.list(), count, 0u32, &mut size)
        })?;
        Ok(attributes)
    }

    pub(crate) fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buffer.as_mut_ptr().cast()
    }

    /// `value` must point at `size` bytes that outlive every use of the list.
    pub(crate) fn update(
        &mut self,
        attribute: u32,
        value: *const std::ffi::c_void,
        size: usize,
    ) -> io::Result<()> {
        // As the caller guarantees.
        check(unsafe {
            UpdateProcThreadAttribute(
                self.list(),
                0u32,
                attribute as usize,
                value,
                size,
                ptr::null_mut(),
                ptr::null(),
            )
        })
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // The list was initialized in `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// The command line for `argv`, NUL-terminated, each argument quoted as the
/// Microsoft C runtime parses it.
pub(crate) fn command_line(argv: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Vec<u16> {
    let mut line = Vec::new();
    for argument in argv {
        if !line.is_empty() {
            line.push(u16::from(b' '));
        }
        quote(argument.as_ref(), &mut line);
    }
    // The terminating NUL; spelled with its type so it is never mutated.
    line.push(0u16);
    line
}

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

fn quote(argument: &OsStr, line: &mut Vec<u16>) {
    let units: Vec<u16> = argument.encode_wide().collect();
    if plain(&units) {
        line.extend(units);
        return;
    }
    line.push(QUOTE);
    let mut backslashes = 0;
    for unit in units {
        backslashes = escaped(unit, backslashes, line);
    }
    line.extend(std::iter::repeat_n(BACKSLASH, 2 * backslashes));
    line.push(QUOTE);
}

/// Whether `units` needs no quotes: it is not empty and holds no space, tab,
/// newline, vertical tab or quote.
fn plain(units: &[u16]) -> bool {
    !units.is_empty()
        && !units
            .iter()
            .any(|&unit| matches!(unit, 0x20 | 0x09 | 0x0A | 0x0B | 0x22))
}

/// Adds `unit` inside quotes after `backslashes` held back; the backslashes
/// now held back. Backslashes before a quote double, and the quote is escaped.
fn escaped(unit: u16, backslashes: usize, line: &mut Vec<u16>) -> usize {
    if unit == BACKSLASH {
        return backslashes + 1;
    }
    let count = if unit == QUOTE {
        2 * backslashes + 1
    } else {
        backslashes
    };
    line.extend(std::iter::repeat_n(BACKSLASH, count));
    line.push(unit);
    0
}

/// `text` as a NUL-terminated UTF-16 string.
pub(crate) fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0u16)).collect()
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

pub(crate) fn check(result: BOOL) -> io::Result<()> {
    if result == FALSE {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_test_term::give_up;
    use std::{ffi::OsString, os::windows::process::CommandExt};
    use windows_sys::Win32::{
        Foundation::STILL_ACTIVE,
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };

    fn line(argv: &[&str]) -> String {
        let mut line = command_line(argv);
        assert_eq!(line.pop(), Some(0));
        String::from_utf16(&line).unwrap()
    }

    #[test]
    fn arguments_are_quoted_as_the_c_runtime_parses_them() {
        assert_eq!(line(&["cmd.exe", "/d"]), "cmd.exe /d");
        assert_eq!(
            line(&[r"C:\Program Files\x.exe", ""]),
            r#""C:\Program Files\x.exe" """#
        );
        assert_eq!(line(&["a", r#"say "hi""#]), r#"a "say \"hi\"""#);
        assert_eq!(
            line(&["a", "tab\there", "nl\nx", "vt\x0bx"]),
            "a \"tab\there\" \"nl\nx\" \"vt\x0bx\""
        );
        assert_eq!(line(&["a", r#"\"q"#, r#"\\"r"#]), r#"a "\\\"q" "\\\\\"r""#);
        assert_eq!(
            line(&["a", r"dir\ x\", r"y z\\"]),
            r#"a "dir\ x\\" "y z\\\\""#
        );
        assert_eq!(line(&[r"plain\path"]), r"plain\path");
        assert_eq!(line(&[] as &[&str]), "");
    }

    /// Each read through one filter, and what it passed of each.
    fn filtered(reads: &[&[u8]]) -> Vec<Vec<u8>> {
        let mut start_up = StartUp::default();
        reads.iter().map(|read| start_up.filter(read)).collect()
    }

    #[test]
    fn the_start_up_negotiation_is_dropped_and_the_output_after_it_kept() {
        let negotiation = b"\x1b[1t\x1b[c\x1b[?1004h\x1b[?9001h";
        assert_eq!(
            filtered(&[&[negotiation.as_slice(), b"\x1b[?7lhi"].concat()]),
            [b"\x1b[?7lhi".to_vec()]
        );
        // A sequence split across reads is held until it is whole.
        let one_by_one: Vec<&[u8]> = negotiation.chunks(1).collect();
        let passed = filtered(&[one_by_one.as_slice(), &[b"x"]].concat());
        assert!(passed[..negotiation.len()].iter().all(Vec::is_empty));
        assert_eq!(passed[negotiation.len()], b"x");
        // The start of another sequence is held, then passed whole.
        assert_eq!(
            filtered(&[b"\x1b[c\x1b[", b"?25l", b"\x1b[c"]),
            [Vec::new(), b"\x1b[?25l".to_vec(), b"\x1b[c".to_vec()]
        );
        // Once the command's output began, a negotiation sequence is its own.
        assert_eq!(
            filtered(&[b"a", b"\x1b[?1004h"]),
            [b"a".to_vec(), b"\x1b[?1004h".to_vec()]
        );
    }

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
    fn a_failed_call_is_the_last_error_and_a_negative_hresult_fails() {
        assert!(check(1).is_ok());
        assert!(check(FALSE).is_err());
        assert!(hresult(0).is_ok());
        assert!(hresult(1).is_ok());
        assert_eq!(
            hresult(-2147024894).unwrap_err().to_string(),
            "HRESULT 0x80070002"
        );
    }

    /// A clock that only records each pause it is asked for.
    #[derive(Default)]
    struct Recorded(RefCell<Vec<Duration>>);

    impl Pause for Recorded {
        fn pause(&self, timeout: Duration) {
            self.0.borrow_mut().push(timeout);
        }
    }

    /// An output side with nothing read yet, and the sender its thread would
    /// hold.
    fn output(discarding: bool) -> (SyncSender<io::Result<Vec<u8>>>, Output) {
        let (sender, chunks) = mpsc::sync_channel(QUEUED);
        let output = Output {
            chunks,
            pending: RefCell::default(),
            discarding: Arc::new(AtomicBool::new(discarding)),
        };
        (sender, output)
    }

    /// After a hang-up no output will come, so a wait passes its whole timeout
    /// rather than return at once and let the daemon's loop spin.
    #[test]
    fn once_the_output_is_dropped_a_wait_passes_its_whole_timeout() {
        let (_sender, output) = output(true);
        let clock = Recorded::default();
        output.wait_on(Duration::from_secs(7), &clock);
        assert_eq!(*clock.0.borrow(), [Duration::from_secs(7)]);
    }

    #[test]
    fn a_wait_for_output_already_there_takes_it_without_pausing() {
        let (sender, output) = output(false);
        sender.send(Ok(b"ab".to_vec())).unwrap();
        let clock = Recorded::default();
        output.wait_on(Duration::from_secs(7), &clock);
        assert!(clock.0.borrow().is_empty());
        assert_eq!(output.read(&mut [0u8; 4]).unwrap(), 2);
    }

    /// Set when the test binary runs as the Ctrl+Break helper, as the daemon
    /// runs itself.
    const BREAK_HELPER: &str = "CLIMON2_PTY_BREAK_HELPER";
    /// The test that is the helper's role.
    const HELPER_TEST: &str = "pty::windows::tests::the_break_helper";

    /// The helper's role, when [`BREAK_HELPER`] is set: [`break_console`] for
    /// the leader its last argument names, then a wait for that leader's end, by
    /// which time the Ctrl+Break has reached this process too.
    #[test]
    fn the_break_helper() {
        if std::env::var_os(BREAK_HELPER).is_none() {
            return;
        }
        let leader: u32 = std::env::args().next_back().unwrap().parse().unwrap();
        break_console(leader).unwrap();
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
    /// ends it, once it has written its countdown: only a leader that has
    /// joined its console can be attached to and broken. It waits `timeout`'s
    /// longest, over a day, so it cannot end by itself first (#1760). It is
    /// named by its full path: a `PATH` from Git Bash, as on the own Windows
    /// runner, finds GNU `timeout` first, which refuses `/t` and ends at once.
    /// The countdown is known by its number, which no display language
    /// changes and which starts with 999 for its first quarter hour, however
    /// late the pseudoconsole first paints it; a wait that gives up shows what
    /// the leader wrote and whether it ended.
    fn waiting_leader() -> Hosted {
        let timeout =
            Path::new(&std::env::var_os("SystemRoot").unwrap()).join(r"System32\timeout.exe");
        let hosted = started(
            &[timeout.to_str().unwrap(), "/t", "99999"],
            &std::env::temp_dir(),
        )
        .unwrap();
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
    fn ended(hosted: &Hosted) -> u32 {
        give_up::wait_for("the leader's end", || hosted.try_wait().unwrap())
    }

    /// #326: `send_break` starts the helper, detached and given the leader's
    /// PID, and its Ctrl+Break ends a program that keeps the default handler.
    #[test]
    fn send_break_gives_the_leaders_console_ctrl_break() {
        let hosted = waiting_leader();
        hosted.send_break(&mut helper()).unwrap();
        assert_eq!(ended(&hosted), STATUS_CONTROL_C_EXIT as u32);
    }

    /// #326: a helper with no console of its own gives the leader's console
    /// Ctrl+Break, and handles its own, so it ends as it chooses.
    #[test]
    fn break_console_breaks_the_leaders_console_and_the_helper_survives() {
        let hosted = waiting_leader();
        let status = helper()
            .arg(hosted.pid().to_string())
            .creation_flags(DETACHED_PROCESS)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{status:?}");
        assert_eq!(ended(&hosted), STATUS_CONTROL_C_EXIT as u32);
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
