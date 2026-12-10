//! The processes a test's product runs, found by where their executables
//! are (#550): a scenario that kills a program outright finds it here.
use std::{
    fs,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        Threading::{
            OpenProcess, OpenThread, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            ResumeThread, SuspendThread, THREAD_SUSPEND_RESUME,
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

/// Process `root` and every process under it, each as `pid parent image`,
/// for a failure's message. A reused parent id may add a stranger.
pub fn tree(root: u32) -> Vec<String> {
    // Taking a snapshot has no preconditions.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return vec!["no process snapshot".to_owned()];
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
