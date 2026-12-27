//! The plugin process start on Windows (#2441, spec #2370 "Windows"): one
//! `CreateProcessW` of the program by its full path. The plugin is created
//! inside a job of its own, so no instruction of it ever runs outside that
//! job, and even a host that is killed during the start leaves nothing. The
//! job nests in whatever job the host is in, lets nothing break away, and
//! ends everything in it when its one handle closes, which is how a plugin
//! ends with its host however the host went.
//!
//! The plugin inherits its ends of the three pipes, named in a handle list,
//! and no other handle. `CREATE_NO_WINDOW` gives it a console of its own
//! that has no window, which the console programs it starts share: it can
//! neither read the keys typed at its host's terminal nor write there. Its
//! error mode keeps the system's own error boxes away too.
//!
//! Its streams are anonymous pipes. The host looks how much one holds
//! before it reads, and its end of the standard input takes only what fits,
//! so no call waits for the plugin.
use super::{MOST_READ, Output};
use crate::windows::{
    Attributes, check, command_line, exited, kill_on_close_job, open, started, wide,
};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    },
    path::Path,
    ptr,
    sync::{Mutex, PoisonError},
};
use windows_sys::Win32::{
    Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation, TRUE},
    System::{
        Diagnostics::Debug::{
            GetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
        },
        JobObjects::{JobObjectBasicProcessIdList, QueryInformationJobObject, TerminateJobObject},
        Pipes::{CreatePipe, PIPE_NOWAIT, PeekNamedPipe, SetNamedPipeHandleState},
        Threading::{
            CREATE_NO_WINDOW, CreateProcessW, EXTENDED_STARTUPINFO_PRESENT, INFINITE,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION,
            PROCESS_NAME_WIN32, QueryFullProcessImageNameW, STARTF_USESTDHANDLES, STARTUPINFOEXW,
            WaitForSingleObject,
        },
    },
};

/// The job's last handle is the host's, so it closes with the host.
pub(super) const ENDS_WITH_HOST: bool = true;

/// How much each pipe holds.
const PIPE_HOLDS: u32 = 65_536;

/// How much is offered to the standard input at a time. A pipe that never
/// waits may take none of a write that does not fit whole, so each is
/// small beside what the pipe holds.
const PIECE: usize = 4_096;

/// The exit code of what a kill ends.
const KILLED: u32 = 1;

/// The most code units a Windows path can hold.
const LONGEST_PATH: usize = 32_767;

/// The most processes of one plugin's job that can be counted.
const MOST_COUNTED: usize = 1_024;

pub(super) struct Process {
    /// The plugin's own process. While this is open its number names no
    /// other process.
    process: OwnedHandle,
    pid: u32,
    /// The job of this one start: the plugin and everything it starts. No
    /// other process has a handle to it.
    job: OwnedHandle,
    /// The plugin's standard input, until it is closed.
    input: Option<File>,
    output: File,
    diagnostics: File,
    /// Set once the plugin's process has exited: how much of what its
    /// standard output held then has still to be given.
    owed: Option<usize>,
}

pub(super) fn start(program: &Path, home: &Path, arguments: &[&str]) -> io::Result<Process> {
    let pipes = Pipes::new()?;
    let job = kill_on_close_job(0u32)?;
    let words = std::iter::once(program.as_os_str()).chain(arguments.iter().map(OsStr::new));
    let mut start = Start {
        program: wide(program.as_os_str()),
        line: command_line(words),
        home: wide(home.as_os_str()),
        streams: pipes.its_streams()?,
        job: job.as_raw_handle(),
    };
    let (process, _thread, pid) = without_error_boxes(|| start.create())?;
    Ok(Process {
        process,
        pid,
        job,
        input: Some(pipes.input),
        output: pipes.output,
        diagnostics: pipes.diagnostics,
        owed: None,
    })
}

/// The three pipes of one start: the host's ends, and the plugin's, which
/// this process closes once the plugin has them.
struct Pipes {
    input: File,
    output: File,
    diagnostics: File,
    its: [File; 3],
}

impl Pipes {
    fn new() -> io::Result<Self> {
        let (its_input, input) = pipe()?;
        let (output, its_output) = pipe()?;
        let (diagnostics, its_diagnostics) = pipe()?;
        never_wait(&input)?;
        Ok(Self {
            input,
            output,
            diagnostics,
            its: [its_input, its_output, its_diagnostics],
        })
    }

    /// The plugin's standard input, output and error.
    fn its_streams(&self) -> io::Result<[RawHandle; 3]> {
        let [input, output, diagnostics] = &self.its;
        Ok([
            inheritable(input)?,
            inheritable(output)?,
            inheritable(diagnostics)?,
        ])
    }
}

/// What `CreateProcessW` is given. The strings are NUL-terminated.
struct Start {
    program: Vec<u16>,
    line: Vec<u16>,
    home: Vec<u16>,
    /// The plugin's standard input, output and error: open, inheritable,
    /// and all that it inherits.
    streams: [RawHandle; 3],
    job: RawHandle,
}

impl Start {
    /// The attributes that name the job and all that is inherited. They
    /// point into this `Start`.
    fn attributes(&self) -> io::Result<Attributes> {
        let mut attributes = Attributes::new(2)?;
        attributes.update(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            self.streams.as_ptr().cast(),
            size_of_val(&self.streams),
        )?;
        attributes.update(
            PROC_THREAD_ATTRIBUTE_JOB_LIST,
            (&raw const self.job).cast(),
            size_of_val(&self.job),
        )?;
        Ok(attributes)
    }

    fn create(&mut self) -> io::Result<(OwnedHandle, OwnedHandle, u32)> {
        let mut attributes = self.attributes()?;
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        [
            startup.StartupInfo.hStdInput,
            startup.StartupInfo.hStdOutput,
            startup.StartupInfo.hStdError,
        ] = self.streams;
        startup.lpAttributeList = attributes.list();
        let mut information = PROCESS_INFORMATION::default();
        // NUL-terminated program, folder and mutable command line, this
        // process's own environment, and the extended startup information,
        // whose lists name open handles that outlive the call.
        check(unsafe {
            CreateProcessW(
                self.program.as_ptr(),
                self.line.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                TRUE,
                CREATE_NO_WINDOW | EXTENDED_STARTUPINFO_PRESENT,
                ptr::null(),
                self.home.as_ptr(),
                &startup.StartupInfo,
                &mut information,
            )
        })?;
        Ok(started(information))
    }
}

/// Runs `create`, whose process shows no box of the system's when a library
/// of its is missing or it crashes: a process takes its error mode from the
/// one that starts it. This process has its own mode back afterwards.
fn without_error_boxes<T>(create: impl FnOnce() -> T) -> T {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    // Neither call takes a pointer.
    let own = unsafe { GetErrorMode() };
    unsafe { SetErrorMode(own | SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    let created = create();
    // As above.
    unsafe { SetErrorMode(own) };
    created
}

/// A pipe's reading and writing end. No program inherits either.
fn pipe() -> io::Result<(File, File)> {
    let (mut reader, mut writer) = (ptr::null_mut(), ptr::null_mut());
    // The call writes two handles.
    check(unsafe { CreatePipe(&mut reader, &mut writer, ptr::null(), PIPE_HOLDS) })?;
    // Both are new and owned by nothing else.
    Ok(unsafe { (File::from_raw_handle(reader), File::from_raw_handle(writer)) })
}

/// Makes `end` a handle a program can inherit. Only the handle list passes
/// it on.
fn inheritable(end: &File) -> io::Result<RawHandle> {
    let end = end.as_raw_handle();
    // The handle is open.
    check(unsafe { SetHandleInformation(end, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
    Ok(end)
}

/// Makes a write to `input` take what fits and return. The plugin's own end
/// is left as it is.
fn never_wait(input: &File) -> io::Result<()> {
    let mode = PIPE_NOWAIT;
    // The handle is open; the call reads one u32.
    check(unsafe {
        SetNamedPipeHandleState(input.as_raw_handle(), &mode, ptr::null(), ptr::null())
    })
}

impl Process {
    pub(super) fn send(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let Some(input) = &mut self.input else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let mut taken = 0;
        for piece in bytes.chunks(PIECE) {
            let part = input.write(piece)?;
            taken += part;
            if part < piece.len() {
                break;
            }
        }
        Ok(taken)
    }

    pub(super) fn close(&mut self) {
        self.input = None;
    }

    /// Once the plugin's own process has exited this is closed as soon as
    /// what the plugin wrote is given, even while a process it started
    /// holds the pipe open: that is what has the host end the job.
    pub(super) fn output(&mut self) -> Output {
        self.note_exit();
        let seen = look(&mut self.output, self.owed.unwrap_or(MOST_READ));
        match (&mut self.owed, seen) {
            (Some(_), Output::Nothing) => Output::Closed,
            (Some(owed), Output::Bytes(bytes)) => {
                *owed -= bytes.len();
                Output::Bytes(bytes)
            }
            (_, seen) => seen,
        }
    }

    /// The first time the plugin's process is seen to have exited, notes how
    /// much its standard output holds.
    fn note_exit(&mut self) {
        if self.owed.is_none() && exited(&self.process) {
            self.owed = Some(held(&self.output).unwrap_or_default());
        }
    }

    pub(super) fn diagnostics(&mut self) -> Output {
        look(&mut self.diagnostics, MOST_READ)
    }

    /// The job holds the plugin, while it runs, what it started, and the
    /// system's own host of each console among them, which is no program of
    /// the plugin's.
    pub(super) fn left_running(&self) -> io::Result<usize> {
        let mut members = Members::default();
        // The job is open, and the call writes at most one `Members`.
        check(unsafe {
            QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicProcessIdList,
                (&raw mut members).cast(),
                size_of::<Members>() as u32,
                ptr::null_mut(),
            )
        })?;
        let running = members.pids.iter().take(members.listed as usize);
        let started = running.filter(|&&pid| pid != self.pid as usize);
        Ok(started.filter(|&&pid| is_a_program(pid as u32)).count())
    }

    pub(super) fn kill(&mut self) {
        self.input = None;
        // Both handles are open. The plugin is in the job, so the wait
        // always ends. A job with nothing left in it takes this too.
        unsafe {
            TerminateJobObject(self.job.as_raw_handle(), KILLED);
            WaitForSingleObject(self.process.as_raw_handle(), INFINITE);
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.kill();
    }
}

/// `JOBOBJECT_BASIC_PROCESS_ID_LIST` with room for [`MOST_COUNTED`].
#[repr(C)]
struct Members {
    assigned: u32,
    listed: u32,
    pids: [usize; MOST_COUNTED],
}

impl Default for Members {
    fn default() -> Self {
        // The call writes them before anything reads them. Spelled with
        // their types: any other start is an equivalent mutant.
        Self {
            assigned: 0u32,
            listed: 0u32,
            pids: [0usize; MOST_COUNTED],
        }
    }
}

/// Whether the process `pid` of a job runs a program that the plugin
/// started, and not the system's console host. One that is ending has no
/// name any more, and is not counted.
fn is_a_program(pid: u32) -> bool {
    let name = open(pid).ok().flatten().and_then(|process| image(&process));
    name.is_some_and(|name| {
        let file = Path::new(&name).file_name().unwrap_or_default();
        !file.eq_ignore_ascii_case("conhost.exe")
    })
}

/// The full path of the program that `process` runs.
fn image(process: &OwnedHandle) -> Option<OsString> {
    let mut name = vec![0u16; LONGEST_PATH];
    let mut length = LONGEST_PATH as u32;
    // The handle is open with PROCESS_QUERY_LIMITED_INFORMATION; the call
    // writes at most `length` units, and sets it to how many it wrote.
    let read = unsafe {
        QueryFullProcessImageNameW(
            process.as_raw_handle(),
            PROCESS_NAME_WIN32,
            name.as_mut_ptr(),
            &mut length,
        )
    };
    check(read).ok()?;
    Some(OsString::from_wide(&name[..length as usize]))
}

/// How many bytes `pipe` holds now, or `None` once every writer has closed
/// it and it holds none.
fn held(pipe: &File) -> Option<usize> {
    let mut held = 0u32;
    // The handle is open; the call writes one u32 and takes no byte.
    let looked = check(unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            ptr::null_mut(),
            0u32,
            ptr::null_mut(),
            &mut held,
            ptr::null_mut(),
        )
    });
    looked.ok().map(|()| held as usize)
}

/// What `pipe` holds now, up to `most` bytes and [`MOST_READ`]. Nothing
/// else reads it, so a read of no more than it holds never waits.
fn look(pipe: &mut File, most: usize) -> Output {
    let Some(held) = held(pipe) else {
        return Output::Closed;
    };
    // Spelled `0u8`: what is not read into is cut off, so any other start is
    // an equivalent mutant.
    let mut bytes = vec![0u8; held.min(most).min(MOST_READ)];
    if bytes.is_empty() {
        return Output::Nothing;
    }
    match pipe.read(&mut bytes) {
        Ok(read) => {
            bytes.truncate(read);
            Output::Bytes(bytes)
        }
        Err(_) => Output::Closed,
    }
}
