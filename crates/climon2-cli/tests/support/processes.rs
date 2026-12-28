//! The processes a test's product runs, found by where their executables
//! are (#550): a scenario that kills a program outright finds it here.
use super::Home;
use climon2_test_term::{App, Terminal};
use std::{
    fs,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, STATUS_CONTROL_C_EXIT, WAIT_OBJECT_0},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        Threading::{
            GetExitCodeProcess, OpenProcess, OpenThread, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, ResumeThread, SuspendThread,
            THREAD_SUSPEND_RESUME, WaitForSingleObject,
        },
    },
};

/// Suspends every thread of process `pid`, as `SIGSTOP` stops a process
/// on Unix: it stays alive and answers nothing.
pub fn suspend(pid: u32) {
    each_thread(pid, |thread| {
        // The handle is open with suspend access.
        unsafe { SuspendThread(thread) };
    });
}

/// Resumes every thread [`suspend`] suspended in process `pid`.
pub fn resume(pid: u32) {
    each_thread(pid, |thread| {
        // The handle is open with resume access.
        unsafe { ResumeThread(thread) };
    });
}

/// Runs `act` on a handle to each thread of process `pid`.
fn each_thread(pid: u32, act: impl Fn(windows_sys::Win32::Foundation::HANDLE)) {
    // Taking a snapshot has no preconditions.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    assert_ne!(raw, INVALID_HANDLE_VALUE, "a thread snapshot");
    // A new handle nothing else owns.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = THREADENTRY32 {
        dwSize: u32::try_from(size_of::<THREADENTRY32>()).unwrap(),
        ..THREADENTRY32::default()
    };
    // The snapshot is open and `entry` names its own size.
    let mut more = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) } != 0;
    while more {
        if entry.th32OwnerProcessID == pid {
            // Opening by thread ID has no preconditions.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if !thread.is_null() {
                // A new handle nothing else owns.
                let thread = unsafe { OwnedHandle::from_raw_handle(thread) };
                act(thread.as_raw_handle());
            }
        }
        // As for the first entry.
        more = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) } != 0;
    }
}

/// The running processes whose executable is `name` in `folder` or a
/// folder under it.
pub fn named(folder: &Path, name: &str) -> Vec<u32> {
    // Canonical, so a short (8.3) temporary folder matches the long image path.
    let folder = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_owned());
    let folder = comparable(&format!("{}\\", folder.display()));
    let name = format!("\\{}", name.to_lowercase());
    // Taking a snapshot has no preconditions.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    // A new handle nothing else owns.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap(),
        ..PROCESSENTRY32W::default()
    };
    let mut pids = Vec::new();
    // The snapshot is open and `entry` names its own size.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) } != 0;
    while more {
        let found = image(entry.th32ProcessID)
            .is_some_and(|path| path.starts_with(&folder) && path.ends_with(&name));
        if found {
            pids.push(entry.th32ProcessID);
        }
        // As for the first entry.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) } != 0;
    }
    pids
}

/// The one running process whose executable is `name` under `folder`.
pub fn one(folder: &Path, name: &str) -> u32 {
    let pids = named(folder, name);
    let [pid] = pids[..] else {
        panic!("{name} under {}: {pids:?}", folder.display());
    };
    pid
}

/// Every running process as `(pid, parent, file name)`; none without a
/// snapshot.
fn every() -> Vec<(u32, u32, String)> {
    // Taking a snapshot has no preconditions.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    // A new handle nothing else owns.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap(),
        ..PROCESSENTRY32W::default()
    };
    let mut all = Vec::new();
    // The snapshot is open and `entry` names its own size.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) } != 0;
    while more {
        let file = &entry.szExeFile;
        let length = file
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(file.len());
        let name = String::from_utf16_lossy(&file[..length]);
        all.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
        // As for the first entry.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) } != 0;
    }
    all
}

/// Process `root` and every process under it, each as `pid parent image`,
/// for a failure's message. A reused parent id may add a stranger.
pub fn tree(root: u32) -> Vec<String> {
    let all = every();
    if all.is_empty() {
        return vec!["no process snapshot".to_owned()];
    }
    let mut under = vec![root];
    let mut grown = true;
    while grown {
        grown = false;
        for (pid, parent, _) in &all {
            if under.contains(parent) && !under.contains(pid) {
                under.push(*pid);
                grown = true;
            }
        }
    }
    all.iter()
        .filter(|(pid, _, _)| under.contains(pid))
        .map(|(pid, parent, name)| {
            let image = image(*pid).unwrap_or_else(|| name.clone());
            format!("{pid} {parent} {image}")
        })
        .collect()
}

/// A session's command, held open by the test: Windows itself then says how
/// it ended, whatever climon2 reports (#2179).
pub struct Leader(OwnedHandle);

impl Leader {
    /// The running `program` that `daemon`, its session's daemon, started.
    pub fn of(daemon: u32, program: &Path) -> Self {
        let file = program.file_name().unwrap().to_string_lossy();
        let started: Vec<u32> = every()
            .into_iter()
            .filter(|(_, parent, name)| *parent == daemon && name.eq_ignore_ascii_case(&file))
            .map(|(pid, _, _)| pid)
            .collect();
        let [pid] = started[..] else {
            panic!("{file} of daemon {daemon}: {:?}", tree(daemon));
        };
        let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        // Opening by PID has no preconditions.
        let raw = unsafe { OpenProcess(access, 0, pid) };
        assert!(!raw.is_null(), "{file}, process {pid}, is not running");
        // A new handle nothing else owns.
        Self(unsafe { OwnedHandle::from_raw_handle(raw) })
    }

    /// The status Windows keeps for the command, which must have ended.
    pub fn status(&self) -> u32 {
        let process = self.0.as_raw_handle();
        // The handle is open with SYNCHRONIZE; a zero timeout only looks.
        let ended = unsafe { WaitForSingleObject(process, 0) } == WAIT_OBJECT_0;
        assert!(ended, "the command still runs");
        let mut status = 0;
        // The handle is open with query access; the call writes one DWORD.
        assert_ne!(unsafe { GetExitCodeProcess(process, &mut status) }, 0);
        status
    }
}

/// The statuses `app` can end with once its console closes. vim's close
/// handler ends it with 1. Edit's handler wakes its main thread, which leaves
/// the editor's loop and ends with 0, and returns, upon which Windows ends
/// the process with `STATUS_CONTROL_C_EXIT`: whichever comes first (#2179).
fn close_statuses(app: App) -> &'static [u32] {
    match app {
        App::Vim => &[1],
        App::Edit => &[0, STATUS_CONTROL_C_EXIT as u32],
    }
}

/// `WIN-02` for an app: after `c2 kill` its attached client, in `terminal`,
/// exits with the very status Windows keeps for the app, and that is one the
/// app can end with as its console closes.
pub fn ends_as_its_app(app: App, leader: &Leader, terminal: &mut Terminal, home: &Home) {
    let client = terminal.wait_exit().unwrap();
    let own = leader.status();
    let told = format!(
        "{app:?} ended with {own:#x} and its client with {client:#x}: {}\nLOGS:\n{}",
        terminal.screen(),
        home.logs()
    );
    assert_eq!(client, own, "{told}");
    assert!(close_statuses(app).contains(&own), "{told}");
}

/// The path of process `pid`'s executable, if it can be read, compared in
/// lower case without the `\\?\` prefix.
fn image(pid: u32) -> Option<String> {
    // Opening by PID has no preconditions.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    // A new handle nothing else owns.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut buffer = vec![0u16; 32_768];
    let mut length = u32::try_from(buffer.len()).unwrap();
    // The handle is open with query access; `length` is the buffer's size.
    let read = unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, buffer.as_mut_ptr(), &mut length)
    };
    (read != 0).then(|| comparable(&String::from_utf16_lossy(&buffer[..length as usize])))
}

fn comparable(path: &str) -> String {
    path.trim_start_matches(r"\\?\").to_lowercase()
}
