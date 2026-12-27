//! The scenarios' machine on Windows.
use std::{
    ffi::OsString,
    fs, io,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command},
    ptr,
};
use windows_sys::{
    Win32::{
        Foundation::{
            CompareObjectHandles, DUPLICATE_SAME_ACCESS, DuplicateHandle, FALSE, HANDLE, HWND,
            INVALID_HANDLE_VALUE, LPARAM, TRUE,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                CREATE_NO_WINDOW, GetCurrentProcess, OpenProcess, PROCESS_ACCESS_RIGHTS,
                PROCESS_DUP_HANDLE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW, TerminateProcess,
            },
        },
        UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
    },
    core::BOOL,
};

pub fn copy_program(from: &Path, to: &Path) {
    fs::copy(from, to).unwrap();
}

/// Files have no mode here. What the test makes in its temporary folder is
/// its user's own.
pub fn mode(_path: &Path, _mode: u32) {}

/// Every process that runs a file under `root`, by that file.
pub fn processes(root: &Path) -> Vec<String> {
    let files = running().into_iter().filter_map(file_of);
    let ours = files.filter(|file| file.starts_with(plain(root)));
    ours.map(|file| file.display().to_string()).collect()
}

/// How [`processes`] shows `program` started as a plugin.
pub fn as_a_plugin(program: &Path) -> String {
    plain(program).display().to_string()
}

/// `path` without the `\\?\` that a resolved path begins with.
fn plain(path: &Path) -> PathBuf {
    let text = path.to_str().unwrap();
    text.strip_prefix(r"\\?\").unwrap_or(text).into()
}

/// The processes that run now.
fn running() -> Vec<u32> {
    // A snapshot of every process takes no PID.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    assert_ne!(raw, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
    // A new handle nothing else owns.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut pids = Vec::new();
    // The snapshot is open, and the entry states its own size.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != FALSE {
        pids.push(entry.th32ProcessID);
        // As above.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    pids
}

pub fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<OwnedHandle> {
    // Opening by PID has no preconditions.
    let raw = unsafe { OpenProcess(access, FALSE, pid) };
    // A new handle nothing else owns.
    (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// The file the process `pid` runs. None for one that is gone or not this
/// user's.
fn file_of(pid: u32) -> Option<PathBuf> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut name = [0; 1024];
    let mut length = name.len() as u32;
    // The handle is open; the call writes at most `length` units.
    let read = unsafe {
        QueryFullProcessImageNameW(
            process.as_raw_handle(),
            PROCESS_NAME_WIN32,
            name.as_mut_ptr(),
            &mut length,
        )
    };
    (read != FALSE).then(|| OsString::from_wide(&name[..length as usize]).into())
}

/// Every window on the desktop, shown now, of a process that runs a file
/// under `root`, by that file. A console's window can be a terminal
/// program's instead, so each stand-in says itself whether its console has
/// one.
pub fn windows(root: &Path) -> Vec<String> {
    let mut owners: Vec<u32> = Vec::new();
    // `shown` is given `owners` alone, which outlives the call.
    unsafe { EnumWindows(Some(shown), (&raw mut owners) as LPARAM) };
    let files = owners.into_iter().filter_map(file_of);
    let ours = files.filter(|file| file.starts_with(plain(root)));
    ours.map(|file| file.display().to_string()).collect()
}

unsafe extern "system" fn shown(window: HWND, owners: LPARAM) -> BOOL {
    // `windows` passes its own vector and nothing else uses it meanwhile.
    let owners = unsafe { &mut *(owners as *mut Vec<u32>) };
    let mut owner = 0;
    // A window that is gone by now has no owner and is not shown; the call
    // writes one u32.
    unsafe { GetWindowThreadProcessId(window, &mut owner) };
    if unsafe { IsWindowVisible(window) } != FALSE {
        owners.push(owner);
    }
    TRUE
}

/// Starts what `command` names with a console of its own that has no window,
/// and not in this process's.
pub fn without_a_window(command: &mut Command) -> &mut Command {
    command.creation_flags(CREATE_NO_WINDOW)
}

/// Windows has no signal: `child` is ended by another program.
pub fn terminate(child: &Child) {
    // The handle is the child's own, with every access.
    let ended = unsafe { TerminateProcess(child.as_raw_handle(), 1) };
    assert_ne!(ended, FALSE, "{}", io::Error::last_os_error());
}

/// `TerminateProcess`, which nothing can catch.
pub fn kill(child: &Child) {
    terminate(child);
}

/// The most handles of a process that [`holds`] looks at, by far more than
/// a stand-in has. A handle's number is a multiple of four.
const MOST_HANDLES: usize = 16_384;

/// Whether the process `pid` has a handle to the very object that `held` of
/// this process is one to: an inherited or a copied one, not another
/// opening of the same file.
pub fn holds(pid: u32, held: RawHandle) -> bool {
    let process = open(pid, PROCESS_DUP_HANDLE).expect("open the process");
    (1..=MOST_HANDLES).any(|number| {
        let mut copy: HANDLE = ptr::null_mut();
        // The process is open for copying handles; the call writes one.
        let copied = unsafe {
            DuplicateHandle(
                process.as_raw_handle(),
                (number * 4) as HANDLE,
                GetCurrentProcess(),
                &mut copy,
                0,
                FALSE,
                DUPLICATE_SAME_ACCESS,
            )
        };
        if copied == FALSE {
            return false;
        }
        // A new handle nothing else owns.
        let copy = unsafe { OwnedHandle::from_raw_handle(copy) };
        // Both handles are open.
        unsafe { CompareObjectHandles(copy.as_raw_handle(), held) != FALSE }
    })
}
