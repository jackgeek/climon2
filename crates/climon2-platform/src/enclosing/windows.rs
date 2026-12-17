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
    whole(|pids| {
        // The buffer holds as many PIDs as the call is told.
        let count = unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) };
        if count == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(count as usize)
    })
    .or_else(no_console)
}

/// All the PIDs `list` has. It says how many there are, and writes them only
/// to a buffer with room for every one, so it is asked again with more room.
fn whole(mut list: impl FnMut(&mut [u32]) -> io::Result<usize>) -> io::Result<Vec<u32>> {
    let mut room = 64;
    loop {
        // Spelled `0u32`: only the PIDs `list` wrote are kept, so any first
        // value would do, an equivalent mutant.
        let mut pids = vec![0u32; room];
        let count = list(&mut pids)?;
        if count <= room {
            pids.truncate(count);
            return Ok(pids);
        }
        room = count * 2;
    }
}

/// A process with no console shares one with nobody.
fn no_console(error: io::Error) -> io::Result<Vec<u32>> {
    if error.raw_os_error() == Some(ERROR_INVALID_HANDLE as i32) {
        return Ok(Vec::new());
    }
    Err(error)
}

/// The running processes that `parent` started.
fn children(parent: u32) -> io::Result<Vec<u32>> {
    // A snapshot of every process takes no PID. Spelled `0u32`: the system
    // ignores the PID for this kind of snapshot, so any other would be an
    // equivalent mutant.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0u32) };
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

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;

    fn failed(code: u32) -> io::Error {
        io::Error::from_raw_os_error(code as i32)
    }

    fn code(error: io::Error) -> Option<i32> {
        error.raw_os_error()
    }

    /// A list of `PIDS` processes, as the system gives it: with too little
    /// room it writes none. Notes the room each call had.
    fn system<const PIDS: usize>(rooms: &mut Vec<usize>, pids: &mut [u32]) -> io::Result<usize> {
        rooms.push(pids.len());
        assert!(rooms.len() < 3, "asked again with room enough: {rooms:?}");
        if let Some(room) = pids.get_mut(..PIDS) {
            room.fill(7);
        }
        Ok(PIDS)
    }

    /// #681: a list that just fits is taken as it is. One longer than the
    /// buffer is asked for again with twice the room it needs, since more
    /// processes may start meanwhile.
    #[test]
    fn a_list_of_any_length_is_read_whole() {
        let mut rooms = Vec::new();
        assert_eq!(
            whole(|pids| system::<64>(&mut rooms, pids)).unwrap(),
            [7; 64]
        );
        assert_eq!(rooms, [64]);
        let mut rooms = Vec::new();
        assert_eq!(
            whole(|pids| system::<65>(&mut rooms, pids)).unwrap(),
            [7; 65]
        );
        assert_eq!(rooms, [64, 130]);
    }

    /// #681: having no console is no failure, and no process is then on it.
    /// Any other failure is passed on.
    #[test]
    fn only_a_missing_console_lists_no_process() {
        let none: [u32; 0] = [];
        assert_eq!(no_console(failed(ERROR_INVALID_HANDLE)).unwrap(), none);
        let refused = whole(|_| Err(failed(ERROR_ACCESS_DENIED))).or_else(no_console);
        assert_eq!(code(refused.unwrap_err()), Some(ERROR_ACCESS_DENIED as i32));
    }

    /// #681: the list of processes ends with an error of its own. Any other
    /// means it was cut short.
    #[test]
    fn only_the_end_of_the_list_ends_it_well() {
        assert!(listed(failed(ERROR_NO_MORE_FILES)).is_ok());
        let cut = listed(failed(ERROR_ACCESS_DENIED)).unwrap_err();
        assert_eq!(code(cut), Some(ERROR_ACCESS_DENIED as i32));
    }
}
