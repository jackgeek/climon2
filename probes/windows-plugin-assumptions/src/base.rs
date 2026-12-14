//! Helpers taken from the probe of issue #980. Throwaway code for issue #976.
use crate::ffi::*;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Write;
use std::ptr::null_mut;

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ")
}

pub fn emit(value: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

pub fn last_error() -> u32 {
    unsafe { GetLastError() }
}
// ---- processes and windows -------------------------------------------------

#[derive(Clone)]
pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
}

pub fn snapshot() -> Vec<Proc> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut entry);
        while more != 0 {
            out.push(Proc {
                pid: entry.th32ProcessID,
                ppid: entry.th32ParentProcessID,
                name: from_wide(&entry.szExeFile),
            });
            more = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
    }
    out
}

pub fn image_path(pid: u32) -> String {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle == 0 {
            return format!("(open error {})", last_error());
        }
        let mut buffer = [0u16; 1024];
        let mut size = 1024u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 {
            return String::from("(no image name)");
        }
        from_wide(&buffer)
    }
}

/// `root` and every process below it, in breadth-first order.
pub fn tree(all: &[Proc], root: u32, before: &HashSet<u32>) -> Vec<Proc> {
    let mut out: Vec<Proc> = all.iter().filter(|p| p.pid == root).cloned().collect();
    let mut index = 0;
    while index < out.len() {
        let parent = out[index].pid;
        for candidate in all {
            // A process that was there before the start cannot be a descendant;
            // its parent's process ID was reused.
            if candidate.ppid == parent
                && !before.contains(&candidate.pid)
                && !out.iter().any(|p| p.pid == candidate.pid)
            {
                out.push(candidate.clone());
            }
        }
        index += 1;
    }
    out
}

pub struct Window {
    pub hwnd: isize,
    pub pid: u32,
    pub class: String,
    pub title: String,
}

unsafe extern "system" fn collect_window(hwnd: isize, param: isize) -> BOOL {
    if IsWindowVisible(hwnd) != 0 {
        let list = &mut *(param as *mut Vec<Window>);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let mut class = [0u16; 256];
        let mut title = [0u16; 256];
        GetClassNameW(hwnd, class.as_mut_ptr(), 256);
        GetWindowTextW(hwnd, title.as_mut_ptr(), 256);
        list.push(Window { hwnd, pid, class: from_wide(&class), title: from_wide(&title) });
    }
    1
}

pub fn visible_windows() -> Vec<Window> {
    let mut list: Vec<Window> = Vec::new();
    unsafe { EnumWindows(collect_window, &mut list as *mut _ as isize) };
    list
}

// ---- tracked processes -----------------------------------------------------

pub struct Tracked {
    pub label: String,
    pub pid: u32,
    pub handle: HANDLE,
}

pub fn track(label: &str, pid: u32) -> Tracked {
    let access = SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_DUP_HANDLE;
    let mut handle = unsafe { OpenProcess(access, 0, pid) };
    if handle == 0 {
        handle = unsafe { OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    }
    Tracked { label: label.to_string(), pid, handle }
}

pub fn alive(tracked: &[Tracked]) -> Value {
    let list: Vec<Value> = tracked
        .iter()
        .map(|t| {
            let state = if t.handle == 0 {
                json!("could not be opened")
            } else if unsafe { WaitForSingleObject(t.handle, 0) } == WAIT_TIMEOUT {
                json!("alive")
            } else {
                let mut code = 0;
                unsafe { GetExitCodeProcess(t.handle, &mut code) };
                json!(format!("ended, exit code {code}"))
            };
            json!({"label": t.label, "pid": t.pid, "state": state})
        })
        .collect();
    json!(list)
}

pub fn kill_all(tracked: &[Tracked]) {
    for t in tracked {
        if t.handle != 0 {
            unsafe { TerminateProcess(t.handle, 99) };
        }
    }
}

pub fn in_job(tracked: &Tracked, job: HANDLE) -> Value {
    if tracked.handle == 0 {
        return json!("could not be opened");
    }
    let mut result = 0;
    if unsafe { IsProcessInJob(tracked.handle, job, &mut result) } == 0 {
        return json!(format!("error {}", last_error()));
    }
    json!(result != 0)
}

/// Whether `tracked` holds a handle to the same file object as `marker`.
pub fn holds_marker(tracked: &Tracked, marker: HANDLE) -> Value {
    if tracked.handle == 0 {
        return json!("could not be opened");
    }
    let (mut tried, mut found) = (0, Vec::new());
    for value in (4..=0x10000isize).step_by(4) {
        let mut copy = 0;
        let ok = unsafe {
            DuplicateHandle(tracked.handle, value, GetCurrentProcess(), &mut copy, 0, 0, DUPLICATE_SAME_ACCESS)
        };
        if ok == 0 {
            continue;
        }
        tried += 1;
        if unsafe { CompareObjectHandles(copy, marker) } != 0 {
            found.push(format!("0x{value:X}"));
        }
        unsafe { CloseHandle(copy) };
    }
    json!({"handles_examined": tried, "handles_to_the_marker": found})
}

// ---- the host --------------------------------------------------------------

pub fn pipe(parent_reads: bool) -> (HANDLE, HANDLE) {
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let (mut read, mut write) = (0, 0);
    assert!(unsafe { CreatePipe(&mut read, &mut write, &sa, 0) } != 0);
    // Only the child's end stays inheritable.
    let parent = if parent_reads { read } else { write };
    unsafe { SetHandleInformation(parent, HANDLE_FLAG_INHERIT, 0) };
    (read, write)
}
