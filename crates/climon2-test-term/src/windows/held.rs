//! What another process holds, how it was started and how it ended, asked of
//! Windows itself (#1438). A program that restarts for an upgrade hands
//! handles to another process: a test shows what each of them holds then by
//! the objects behind their handles, whatever climon2 says.
use std::{
    fs::File,
    io, mem,
    net::{SocketAddr, TcpListener},
    os::windows::io::{
        AsRawHandle, FromRawHandle, FromRawSocket, IntoRawHandle, OwnedHandle, OwnedSocket,
        RawHandle, RawSocket,
    },
    path::PathBuf,
    ptr,
};
use windows_sys::{
    Wdk::{
        Foundation::{NtQueryObject, OBJECT_INFORMATION_CLASS},
        System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS},
    },
    Win32::{
        Foundation::{
            CompareObjectHandles, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE,
            INVALID_HANDLE_VALUE, STATUS_INFO_LENGTH_MISMATCH, UNICODE_STRING, WAIT_OBJECT_0,
        },
        Networking::WinSock::{SO_ACCEPTCONN, SOL_SOCKET, getsockopt},
        Storage::FileSystem::{
            FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType, GetFinalPathNameByHandleW,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                GetCurrentProcess, GetExitCodeProcess, OpenProcess, PROCESS_DUP_HANDLE,
                PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
                WaitForSingleObject,
            },
        },
    },
};

/// `PROCESSINFOCLASS` of a process's handles and of its command line, which
/// windows-sys does not name.
const HANDLES: PROCESSINFOCLASS = 51;
const COMMAND_LINE: PROCESSINFOCLASS = 60;
/// `OBJECT_INFORMATION_CLASS` of an object's name, which it does not name
/// either.
const OBJECT_NAME: OBJECT_INFORMATION_CLASS = 1;

/// One handle of a process, as `PROCESS_HANDLE_TABLE_ENTRY_INFO` has it.
#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    handle: usize,
    handles: usize,
    pointers: usize,
    access: u32,
    kind: u32,
    attributes: u32,
    reserved: u32,
}

/// The process `pid` open with `access`, if it runs.
fn open(pid: u32, access: u32) -> Option<OwnedHandle> {
    // Opening by process ID has no preconditions.
    let raw = unsafe { OpenProcess(access, 0, pid) };
    // A new handle that nothing else owns.
    (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// What the system says of `process` for `class`, in memory that is aligned
/// for any of its answers.
fn asked(process: &OwnedHandle, class: PROCESSINFOCLASS) -> Vec<usize> {
    let mut memory = vec![0_usize; 512];
    loop {
        let size = u32::try_from(mem::size_of_val(memory.as_slice())).expect("a size");
        // The handle is open, and the memory has the size that is told.
        let status = unsafe {
            NtQueryInformationProcess(
                process.as_raw_handle(),
                class,
                memory.as_mut_ptr().cast(),
                size,
                ptr::null_mut(),
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            memory.resize(memory.len() * 2, 0);
            continue;
        }
        assert!(status >= 0, "ask of a process: {status:#x}");
        return memory;
    }
}

/// The handles of `process`, as they are now.
fn entries(process: &OwnedHandle) -> Vec<Entry> {
    let memory = asked(process, HANDLES);
    // The answer is a count, a reserved word and then as many entries.
    let count = memory[0];
    let first = memory[2..].as_ptr().cast::<Entry>();
    let room = mem::size_of_val(&memory[2..]) / size_of::<Entry>();
    assert!(count <= room, "{count} handles in the room of {room}");
    (0..count).map(|at| unsafe { *first.add(at) }).collect()
}

/// This process's own copy of `handle` of `process`.
fn copied(process: &OwnedHandle, handle: usize) -> Option<OwnedHandle> {
    let mut copy: HANDLE = ptr::null_mut();
    // The process is open for copying its handles; the call writes one.
    let done = unsafe {
        DuplicateHandle(
            process.as_raw_handle(),
            handle as RawHandle,
            GetCurrentProcess(),
            &mut copy,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    };
    // A new handle that nothing else owns.
    (done != 0).then(|| unsafe { OwnedHandle::from_raw_handle(copy) })
}

/// A copy of every handle of the process `pid` on a file, a socket, a pipe
/// or a console: what Windows calls a file. Each keeps what it is on open
/// for as long as the copy lives, a lock on a file too.
///
/// # Panics
///
/// When the process does not run, or keeps one that cannot be copied.
pub fn files(pid: u32) -> Vec<OwnedHandle> {
    // A file of this process's own shows which number the system gives
    // that kind.
    let own = File::open(std::env::current_exe().expect("this program")).expect("a file");
    let this = open(std::process::id(), PROCESS_QUERY_INFORMATION).expect("this process");
    let at = own.as_raw_handle() as usize;
    let kind = entries(&this).into_iter().find(|entry| entry.handle == at);
    let kind = kind.expect("the file's own entry").kind;

    let process = open(pid, PROCESS_QUERY_INFORMATION | PROCESS_DUP_HANDLE);
    let process = process.unwrap_or_else(|| panic!("process {pid} does not run"));
    let all = entries(&process).into_iter();
    all.filter(|entry| entry.kind == kind)
        .filter_map(|entry| {
            let what = format!("handle {} of process {pid} to be copied", entry.handle);
            crate::give_up::wait_for(&what, || {
                // One that was closed meanwhile is held no longer, and its
                // number may be another's by now.
                let held = |now: Entry| now.handle == entry.handle && now.kind == kind;
                let copy = copied(&process, entry.handle);
                let gone = || (!entries(&process).into_iter().any(held)).then_some(None);
                copy.map(Some).or_else(gone)
            })
        })
        .collect()
}

/// A copy of the handle `handle` of the process `pid`.
///
/// # Panics
///
/// When it cannot be copied.
pub fn copy(pid: u32, handle: usize) -> OwnedHandle {
    let process = open(pid, PROCESS_DUP_HANDLE).expect("a process that runs");
    copied(&process, handle).expect("a handle that is open")
}

/// Whether `one` and `other` are on the same open file, socket, pipe or
/// console: one was made from the other, by a copy or by inheritance.
pub fn same(one: &OwnedHandle, other: &OwnedHandle) -> bool {
    // Both handles are open.
    unsafe { CompareObjectHandles(one.as_raw_handle(), other.as_raw_handle()) != 0 }
}

/// What a handle is on.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Object {
    /// A file or a folder.
    File(PathBuf),
    /// A TCP socket that listens at the address.
    Listener(SocketAddr),
    /// Another socket, or a pipe.
    Pipe,
    /// The console, or a part of it. Windows itself gives every program that
    /// starts in a console a handle on it.
    Console,
    /// Another device, such as `NUL`, by the name the system gives it.
    Device(String),
}

/// What `handle` is on. Windows answers for one on which another process
/// waits only once that wait is over, so this is for handles that are known
/// to have none, such as those that two processes share.
pub fn object(handle: &OwnedHandle) -> Object {
    // The handle is open.
    match unsafe { GetFileType(handle.as_raw_handle()) } {
        FILE_TYPE_DISK => Object::File(path(handle)),
        FILE_TYPE_PIPE => listens(handle).map_or(Object::Pipe, Object::Listener),
        _ => match name(handle) {
            name if name.starts_with(r"\Device\ConDrv") => Object::Console,
            name => Object::Device(name),
        },
    }
}

/// The system's name of what `handle` is on.
fn name(handle: &OwnedHandle) -> String {
    let mut memory = vec![0_usize; 512];
    let size = u32::try_from(mem::size_of_val(memory.as_slice())).expect("a size");
    // The handle is open, and the memory has the size that is told.
    let status = unsafe {
        NtQueryObject(
            handle.as_raw_handle(),
            OBJECT_NAME,
            memory.as_mut_ptr().cast(),
            size,
            ptr::null_mut(),
        )
    };
    assert!(status >= 0, "the name of an object: {status:#x}");
    text(&memory)
}

/// The whole path of the open file `handle`, without the `\\?\` prefix.
fn path(handle: &OwnedHandle) -> PathBuf {
    let mut path = vec![0_u16; 32_768];
    let room = u32::try_from(path.len()).expect("its length");
    // The handle is open, and the memory has the room that is told.
    let length =
        unsafe { GetFinalPathNameByHandleW(handle.as_raw_handle(), path.as_mut_ptr(), room, 0) };
    let path = String::from_utf16_lossy(&path[..length as usize]);
    PathBuf::from(path.trim_start_matches(r"\\?\"))
}

/// Where `handle` listens, when it is a TCP socket that does.
fn listens(handle: &OwnedHandle) -> Option<SocketAddr> {
    // A socket of this process's own has the sockets ready.
    TcpListener::bind("127.0.0.1:0").expect("a socket");
    let socket = handle.as_raw_handle() as usize;
    let mut listening = 0_u32;
    let mut size = size_of::<u32>() as i32;
    // The call writes as much as it is told there is room for, and refuses
    // what is no socket.
    let asked = unsafe {
        let to = (&raw mut listening).cast();
        getsockopt(socket, SOL_SOCKET, SO_ACCEPTCONN, to, &mut size)
    };
    if asked != 0 || listening == 0 {
        return None;
    }
    // A copy of the handle, which the socket made of it owns and closes.
    let copy = handle.try_clone().expect("a copy").into_raw_handle() as RawSocket;
    let socket = TcpListener::from(unsafe { OwnedSocket::from_raw_socket(copy) });
    // A socket of another family has no address here.
    socket.local_addr().ok()
}

/// The command line that the process `pid` was started with: none once it
/// has ended.
pub fn command_line(pid: u32) -> Option<String> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    if ended(&process).is_some() {
        return None;
    }
    Some(text(&asked(&process, COMMAND_LINE)))
}

/// The string that an answer of the system in `memory` is: its header, and
/// then its text in the same memory.
fn text(memory: &[usize]) -> String {
    let text = unsafe { *memory.as_ptr().cast::<UNICODE_STRING>() };
    let units = usize::from(text.Length) / size_of::<u16>();
    if units == 0 {
        return String::new();
    }
    let inside = memory.as_ptr_range();
    assert!(inside.contains(&text.Buffer.cast::<usize>().cast_const()));
    // The text is `units` long, aligned for them and inside the memory.
    let text = unsafe { std::slice::from_raw_parts(text.Buffer, units) };
    String::from_utf16_lossy(text)
}

/// The status that `process`, open for asking, ended with, if it has.
fn ended(process: &OwnedHandle) -> Option<u32> {
    /// What the system gives for a process that has not ended.
    const STILL_ACTIVE: u32 = 259;
    let mut status = 0;
    // The handle is open; the call writes one u32.
    let read = unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut status) };
    assert_ne!(read, 0, "{}", io::Error::last_os_error());
    (status != STILL_ACTIVE).then_some(status)
}

/// A process of the test's, kept open so that the system says how it ended.
#[derive(Debug)]
pub struct Observed {
    pub pid: u32,
    /// The name of its program's file.
    pub program: String,
    process: OwnedHandle,
}

impl Observed {
    /// The process `pid`, which runs, and each one above it that started the
    /// one below, up to `root`: the ones that wait for it, when each program
    /// started the next and waits.
    ///
    /// # Panics
    ///
    /// When one of them has ended, or `root` is not among them.
    pub fn up_to(pid: u32, root: u32) -> Vec<Self> {
        let all = processes();
        let mut chain: Vec<Self> = Vec::new();
        let mut next = pid;
        loop {
            let found = all.iter().find(|entry| entry.0 == next);
            let (_, parent, program) =
                found.unwrap_or_else(|| panic!("process {next} does not run, above {chain:?}"));
            let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
            let process = open(next, access).expect("a process that runs");
            chain.push(Self {
                pid: next,
                program: program.clone(),
                process,
            });
            if next == root {
                return chain;
            }
            next = *parent;
        }
    }

    /// The status it ended with, once it has.
    ///
    /// # Panics
    ///
    /// When it does not end within the give-up limit.
    pub fn status(&self) -> u32 {
        let what = format!("process {} ({}) to end", self.pid, self.program);
        crate::give_up::wait_for(&what, || {
            // The handle is open for waiting; a wait of 0 only looks.
            let waited = unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) };
            (waited == WAIT_OBJECT_0).then_some(())
        });
        ended(&self.process).expect("a status")
    }
}

/// Every process that `parent`, which itself started at `since`, started and
/// that still runs. While one is observed, no other process gets its number.
pub(super) fn started_by(parent: u32, since: u64) -> Vec<Observed> {
    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
    let below = processes().into_iter().filter(|entry| entry.1 == parent);
    below
        .filter_map(|(pid, _, program)| {
            let process = open(pid, access)?;
            // An older process names a parent that ended, whose number
            // `parent` has now.
            let started = climon2_platform::process::start_time(pid).ok()??;
            (started >= since).then_some(Observed {
                pid,
                program,
                process,
            })
        })
        .collect()
}

/// The process that runs `program` and that `root`, or a process it started,
/// started: a launcher waits for the program it stands for.
///
/// # Panics
///
/// When there is none.
pub fn below(root: u32, program: &str) -> u32 {
    let all = processes();
    let found = first_below(&all, root, program);
    found.unwrap_or_else(|| panic!("no {program} runs below process {root}: {all:?}"))
}

/// As [`below`], among `all`. A process may name a parent that ended and
/// whose number another process has since, so no more parents are asked for
/// than there are processes.
fn first_below(all: &[(u32, u32, String)], root: u32, program: &str) -> Option<u32> {
    let parent = |pid: &u32| {
        all.iter()
            .find(|entry| entry.0 == *pid)
            .map(|entry| entry.1)
    };
    let is_below = |entry: &&(u32, u32, String)| {
        let above = std::iter::successors(Some(entry.1), parent);
        entry.2 == program && above.take(all.len()).any(|pid| pid == root)
    };
    all.iter().find(is_below).map(|entry| entry.0)
}

/// Every process that runs: its ID, its parent's, and the name of its
/// program's file.
fn processes() -> Vec<(u32, u32, String)> {
    // Taking a snapshot has no preconditions.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    assert_ne!(raw, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
    // A new handle that nothing else owns.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).expect("its size"),
        ..PROCESSENTRY32W::default()
    };
    let mut all = Vec::new();
    // The snapshot is open, and `entry` says its own size.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        let name = entry.szExeFile.split(|unit| *unit == 0).next();
        let name = String::from_utf16_lossy(name.unwrap_or_default());
        all.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::IntoRawSocket;
    use std::process::{Command, Stdio};

    #[test]
    fn a_program_is_found_below_the_process_that_led_to_it_alone() {
        let entry = |pid, parent, name: &str| (pid, parent, name.to_owned());
        let all = [
            entry(2, 1, "relay"),
            entry(3, 9, "c2"),
            entry(4, 3, "cli"),
            entry(5, 4, "relay"),
            // Each names the other, whose number was used again.
            entry(6, 7, "relay"),
            entry(7, 6, "c2"),
        ];
        assert_eq!(first_below(&all, 3, "relay"), Some(5));
        assert_eq!(first_below(&all, 4, "relay"), Some(5));
        assert_eq!(first_below(&all, 5, "relay"), None);
        assert_eq!(first_below(&all, 3, "c2"), None);
    }

    #[test]
    fn a_process_that_this_one_started_is_below_it() {
        // A name of its own: other tests start cmd.exe beside this one.
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("climon2-below.exe");
        let shell = std::env::var_os("ComSpec").unwrap();
        std::fs::copy(shell, &program).unwrap();
        let mut child = Command::new(&program)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        assert_eq!(below(std::process::id(), "climon2-below.exe"), child.id());
        drop(child.stdin.take());
        child.wait().unwrap();
    }

    /// What this process holds is found by what is behind each handle: a
    /// copy is on the same object, and another handle on the same file is
    /// not.
    #[test]
    fn what_a_process_holds_is_told_by_the_object_and_not_by_its_name() {
        let program = std::env::current_exe().unwrap();
        let file = OwnedHandle::from(File::open(&program).unwrap());
        let again = OwnedHandle::from(File::open(&program).unwrap());
        assert!(same(&file, &file.try_clone().unwrap()));
        assert!(!same(&file, &again));
        let held = files(std::process::id());
        assert_eq!(held.iter().filter(|one| same(one, &file)).count(), 1);
        let Object::File(path) = object(&file) else {
            panic!("a file");
        };
        assert_eq!(path.file_name(), program.file_name());
    }

    #[test]
    fn a_socket_that_listens_is_told_from_one_that_is_connected_and_a_pipe() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let stream = std::net::TcpStream::connect(address).unwrap();
        let (reader, _writer) = io::pipe().unwrap();
        let held = |socket: OwnedSocket| {
            // A copy of the handle, which nothing else owns.
            let copy = socket.into_raw_socket() as RawHandle;
            object(&unsafe { OwnedHandle::from_raw_handle(copy) })
        };
        assert_eq!(held(listener.into()), Object::Listener(address));
        assert_eq!(held(stream.into()), Object::Pipe);
        assert_eq!(object(&reader.into()), Object::Pipe);
        let nul = File::open("NUL").unwrap();
        let nul = object(&nul.into());
        assert_eq!(nul, Object::Device(r"\Device\Null".to_owned()));
    }

    /// A process that runs has the command line it was started with, and
    /// this one above it. One that ended has none, and its status is told.
    #[test]
    fn a_process_is_told_by_its_command_line_its_parent_and_its_end() {
        let own = std::process::id();
        assert!(command_line(own).unwrap().contains("test_term"));
        let mut child = Command::new("cmd.exe")
            .args(["/d", "/q", "/k", "prompt $g"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let line = command_line(child.id()).unwrap();
        assert!(line.ends_with("/d /q /k \"prompt $g\""), "{line}");
        let chain = Observed::up_to(child.id(), own);
        let pids: Vec<_> = chain.iter().map(|one| one.pid).collect();
        assert_eq!(pids, [child.id(), own]);
        assert_eq!(chain[0].program.to_lowercase(), "cmd.exe");
        crate::end_process(child.id());
        assert_eq!(chain[0].status(), 1);
        assert_eq!(command_line(child.id()), None);
        child.wait().unwrap();
    }
}
