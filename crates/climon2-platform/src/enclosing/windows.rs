//! A Windows console has no name to compare, but it lists the processes
//! attached to it. The session's command is the one its daemon started on
//! the session's pseudoconsole, and stays attached until the session ends,
//! so a process is on that console when a child of the daemon is too.
use crate::process;
use climon2_core::enclosing::SessionTerminal;
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use windows_sys::Win32::{
    Foundation::{ERROR_INVALID_HANDLE, ERROR_NO_MORE_FILES, FALSE, INVALID_HANDLE_VALUE},
    System::{
        Console::GetConsoleProcessList,
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
    },
};

pub(super) fn started(pid: u32) -> io::Result<Option<u64>> {
    process::start_time(pid)
}

pub(super) fn is_on(terminal: &SessionTerminal) -> io::Result<bool> {
    let attached = attached()?;
    let children = children(terminal.daemon_pid)?;
    Ok(children.iter().any(|child| attached.contains(child)))
}

/// The processes attached to this process's console; none without one.
fn attached() -> io::Result<Vec<u32>> {
    let mut pids = vec![0; 64];
    loop {
        // The buffer holds as many PIDs as the call is told. With too little
        // room it writes none and returns how many there are.
        let count = unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) } as usize;
        if count == 0 {
            return no_console(io::Error::last_os_error());
        }
        if count <= pids.len() {
            pids.truncate(count);
            return Ok(pids);
        }
        pids.resize(count * 2, 0);
    }
}

fn no_console(error: io::Error) -> io::Result<Vec<u32>> {
    if error.raw_os_error() == Some(ERROR_INVALID_HANDLE as i32) {
        return Ok(Vec::new());
    }
    Err(error)
}

/// The running processes that `parent` started.
fn children(parent: u32) -> io::Result<Vec<u32>> {
    // A snapshot of every process takes no PID.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // A new handle this call owns.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut children = Vec::new();
    // The snapshot is open, and the entry states its own size.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != FALSE {
        if entry.th32ParentProcessID == parent {
            children.push(entry.th32ProcessID);
        }
        // As above.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    listed(io::Error::last_os_error()).map(|()| children)
}

/// The list ends with an error of its own.
fn listed(error: io::Error) -> io::Result<()> {
    if error.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
        return Ok(());
    }
    Err(error)
}
