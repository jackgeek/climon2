//! The harness's host on Windows (#388): daemons stopped and resumed with
//! `NtSuspendProcess` and `NtResumeProcess`, attention asked through a
//! named pipe, the zip unpacked with Windows' own `tar` and installed with
//! its `install.exe`, and each user in a short `LOCALAPPDATA` of its own.

use crate::harness::within::Within;
use climon2_test_term::{LocalAppData, Terminal, local_app_data};
use std::{
    ffi::{OsStr, OsString},
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::Command,
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{PIPE_ACCESS_OUTBOUND, WriteFile},
    System::{
        JobObjects::IsProcessInJob,
        Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_TYPE_BYTE, PIPE_WAIT},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{
            GetCurrentProcess, OpenProcess, PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE,
            TerminateProcess,
        },
    },
};

/// The archive's platform suffix.
pub(crate) const SUFFIX: &str = "-windows-x86_64-msvc";
/// The installed launcher.
pub(crate) const LAUNCHER: &str = "c2.exe";
/// Windows skips LIM-13's relay floods, as the owner decided (#519).
pub(crate) const RELAY_FLOOD: bool = false;
/// How a stalled daemon is stopped, as the report says it.
pub(crate) const STOP: &str = "NtSuspendProcess";

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(process: HANDLE) -> i32;
    fn NtResumeProcess(process: HANDLE) -> i32;
}

fn open(pid: i32, access: u32) -> Option<OwnedHandle> {
    // Opening by PID has no preconditions.
    let handle = unsafe { OpenProcess(access, 0, pid as u32) };
    // A new handle, owned here.
    (!handle.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// Suspends every thread of each daemon.
pub(crate) fn stop(daemons: &[i32]) {
    for &daemon in daemons {
        if let Some(process) = open(daemon, PROCESS_SUSPEND_RESUME) {
            // The handle is open with PROCESS_SUSPEND_RESUME.
            unsafe { NtSuspendProcess(process.as_raw_handle()) };
        }
    }
}

/// Resumes each daemon [`stop`] suspended.
pub(crate) fn resume(daemons: &[i32]) {
    for &daemon in daemons {
        if let Some(process) = open(daemon, PROCESS_SUSPEND_RESUME) {
            // As above.
            unsafe { NtResumeProcess(process.as_raw_handle()) };
        }
    }
}

/// Ends a daemon that outlived `c2 kill`.
pub(crate) fn kill(daemon: i32) {
    if let Some(process) = open(daemon, PROCESS_TERMINATE) {
        // The handle is open with PROCESS_TERMINATE.
        unsafe { TerminateProcess(process.as_raw_handle(), 1) };
    }
}

/// Ends outright everything a terminal started: the process it was spawned
/// with and every descendant, found before any is ended.
pub(crate) fn end_all(terminal: &Terminal) {
    for process in crate::sample::descendants(&[pid(terminal)]) {
        kill(process);
    }
}

/// A session's attention channel: a named pipe the harness serves and the
/// workload opens as a file and reads lines from.
#[derive(Clone)]
pub(crate) struct Attention(Arc<Pipe>);

impl std::fmt::Debug for Attention {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("Attention")
            .field(&self.0.name)
            .finish()
    }
}

struct Pipe {
    name: OsString,
    /// The pipe's handle and whether its one client has connected.
    server: Mutex<(OwnedHandle, bool)>,
}

static PIPES: AtomicU32 = AtomicU32::new(0);

impl Attention {
    pub(crate) fn create(_home: &Path, title: &str) -> io::Result<Self> {
        let number = PIPES.fetch_add(1, Ordering::Relaxed);
        let name = OsString::from(format!(
            r"\\.\pipe\climon2-measure-{}-{number}-{title}",
            std::process::id()
        ));
        let wide: Vec<u16> = name.encode_wide_nul();
        // `wide` is a valid NUL-terminated name; the handle is closed by
        // OwnedHandle.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_OUTBOUND,
                PIPE_TYPE_BYTE | PIPE_WAIT,
                1,
                4096,
                0,
                0,
                ptr::null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // A new handle, owned here.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        Ok(Self(Arc::new(Pipe {
            name,
            server: Mutex::new((handle, false)),
        })))
    }

    /// The workload's `--attention` argument.
    pub(crate) fn argument(&self) -> &OsStr {
        &self.0.name
    }

    /// Writes `line` to the workload, once it has opened the pipe.
    pub(crate) fn ask(&self, line: &str) -> io::Result<()> {
        let mut server = self
            .0
            .server
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let handle = server.0.as_raw_handle();
        if !server.1 {
            // The pipe is open; this waits for the workload to connect.
            let connected = unsafe { ConnectNamedPipe(handle, ptr::null_mut()) } != 0
                || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
            if !connected {
                return Err(io::Error::last_os_error());
            }
            server.1 = true;
        }
        let bytes = format!("{line}\n").into_bytes();
        let mut written = 0;
        // The pipe is open and connected; `bytes` is readable.
        let ok = unsafe {
            WriteFile(
                handle,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                ptr::null_mut(),
            )
        } != 0;
        if !ok || written as usize != bytes.len() {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

trait WideNul {
    fn encode_wide_nul(&self) -> Vec<u16>;
}

impl WideNul for OsString {
    fn encode_wide_nul(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain([0]).collect()
    }
}

/// Unpacks the zip `archive` into `into`.
pub(crate) fn extract(archive: &Path, into: &Path) -> Command {
    let mut command = Command::new(system_tool("tar.exe"));
    command.arg("-xf").arg(archive).arg("-C").arg(into);
    command
}

/// The archive's own installer, installing into `home` and leaving the
/// user's PATH alone.
pub(crate) fn installer(payload: &Path, home: &Path) -> Command {
    let mut command = Command::new(payload.join("install.exe"));
    command.arg("--dir").arg(home).arg("--no-modify-path");
    command
}

fn system_tool(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Path::new(&root).join("System32").join(name)
}

/// Where a user's folders go, and what else each user holds: its own
/// short `LOCALAPPDATA`, so its sessions' socket paths fit.
pub(crate) struct Local(LocalAppData);

impl Local {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self(local_app_data()))
    }

    /// The folder each user's temporary folder is made in.
    pub(crate) fn temp_root(&self) -> PathBuf {
        std::env::temp_dir()
    }
}

/// A user's environment: Windows needs its own variables, so the harness's
/// are inherited and these replace theirs.
pub(crate) fn environment(
    local: &Local,
    home: &Path,
    climon2_home: &Path,
    executables: &Path,
) -> (bool, Vec<(&'static str, OsString)>) {
    let mut path = OsString::from(executables);
    path.push(";");
    path.push(system_tool(""));
    path.push(";");
    path.push(std::env::var_os("SystemRoot").unwrap_or_default());
    (
        false,
        vec![
            ("USERPROFILE", home.into()),
            ("CLIMON2_HOME", climon2_home.into()),
            ("LOCALAPPDATA", local.0.path().into()),
            ("PATH", path),
        ],
    )
}

/// Nothing to raise: Windows sets no per-process handle limit a hundred
/// clients approach.
pub(crate) fn raise_descriptor_limit() {}

/// The per-process handle limit, as the report discloses it.
pub(crate) fn descriptor_limit() -> String {
    "handles per process: Windows' own limit (16,777,216)".to_owned()
}

fn output(program: &Path, args: &[&str]) -> String {
    quiet(&mut Command::new(program))
        .args(args)
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// The Windows version and build, as `ver` prints it.
pub(crate) fn os() -> String {
    output(&system_tool("cmd.exe"), &["/d", "/c", "ver"])
}

/// The processor and the physical memory.
pub(crate) fn hardware() -> String {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // `status` is writable and its length set.
    unsafe { GlobalMemoryStatusEx(&mut status) };
    format!(
        "{}; {} bytes of memory",
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default(),
        status.ullTotalPhys
    )
}

/// How the sampler reads processes, as the report says it.
pub(crate) const SAMPLING: &str = "GetProcessTimes, the working set, the handle count and a \
     Toolhelp snapshot";

/// Set in the run the harness starts again outside every job.
const OUTSIDE: &str = "CLIMON2_MEASURE_OUTSIDE";

/// On a host whose job refuses breakaway, such as the `windows-2025`
/// runner, no session daemon `c2 exec` starts could leave it. Unless this
/// is that second run, a run in a job starts itself again outside every job
/// through WMI (climon2-test-term's relay) and passes on what it printed:
/// its success, or none when this run is to measure.
pub(crate) fn outside_every_job() -> io::Result<Option<bool>> {
    let mut in_job = 0;
    // The current-process pseudo handle; `in_job` is writable.
    unsafe { IsProcessInJob(GetCurrentProcess(), ptr::null_mut(), &mut in_job) };
    if in_job == 0 || std::env::var_os(OUTSIDE).is_some() {
        return Ok(None);
    }
    eprintln!("climon2-measure: in a job; running again outside every job");
    let finished = climon2_test_term::Outside::new(std::env::current_exe()?)
        .args(std::env::args_os().skip(1))
        .env(OUTSIDE, "1")
        .run_polled(|poll| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(24 * 60 * 60);
            while std::time::Instant::now() < deadline {
                if let Some(status) = poll() {
                    return Some(status);
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            None
        })?;
    print!("{}", finished.stdout);
    eprint!("{}", finished.stderr);
    Ok(Some(finished.status == 0))
}

/// Whether this process was started as climon2-test-term's relay: then it
/// relays, and does nothing else.
pub(crate) fn relayed() -> bool {
    let relay = std::env::args().any(|argument| argument == "climon2_outside_relay");
    if relay {
        climon2_test_term::relay_outside();
    }
    relay
}

/// The process a terminal was spawned with.
pub(crate) fn pid(terminal: &Terminal) -> i32 {
    terminal.pid() as i32
}

/// Waits until a standalone client attached to `title` shows its session's
/// start line: a pseudoconsole does not show whether the client reads its
/// input raw yet, and the client draws only once it does.
pub(crate) fn input_ready(terminal: &mut Terminal, title: &str, bound: Duration) -> io::Result<()> {
    terminal.wait_for_text_within(&format!("started {title}"), bound)
}

/// The process whose own handles and memory are the client's: the last of
/// the chain the launcher starts and waits for (`c2.exe`, the CLI, then the
/// monitor or the client), or the launcher while it has started none.
pub(crate) fn client(terminal: &Terminal) -> i32 {
    let launcher = pid(terminal);
    crate::sample::descendants(&[launcher])
        .last()
        .copied()
        .unwrap_or(launcher)
}

/// Starts `command` with a console of its own that no one sees, as a
/// script in a terminal would have one: the harness, started outside every
/// job, has none, and each console program would otherwise open a window.
pub(crate) fn quiet(command: &mut Command) -> &mut Command {
    use std::os::windows::process::CommandExt;
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
}

/// Presses Escape, then `z`: the monitor holds a lone Escape until the next
/// key arrives (INP-02), and the pseudoconsole drops the focus report that
/// ends that wait on Unix. The `z` reaches the session, whose workload
/// discards it.
pub(crate) fn escape(terminal: &mut Terminal) -> io::Result<()> {
    use climon2_test_term::{Key, Modifiers};
    terminal.press(Key::Escape, Modifiers::NONE)?;
    terminal.press(Key::Char('z'), Modifiers::NONE)
}

/// Before any thread starts: the pinned ConPTY the harness's terminals use
/// is cached beside the tests' copy, in `target/conpty`, and not beside the
/// workspace, where `climon2-test-term` would put it for an executable
/// outside `target/<profile>/deps`.
pub(crate) fn prepare() {
    const CACHE: &str = "CLIMON2_TEST_CONPTY_CACHE";
    if std::env::var_os(CACHE).is_some() {
        return;
    }
    let target = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.ancestors().nth(2).map(|target| target.join("conpty")));
    if let Some(cache) = target {
        // SAFETY: called first, before the harness starts any thread.
        unsafe { std::env::set_var(CACHE, cache) };
    }
}
