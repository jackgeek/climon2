//! The hand-over seam on Windows (ADR 0003, ADR 0013 decision 5; spec #488,
//! #551): what a relay restarting for an upgrade gives the relay of the new
//! version, which it starts in the same console: its bound listener and its
//! home's lock. Windows cannot replace a running process, so the old relay
//! starts the new one through a handle list that names only those two and
//! the console's standard handles, closes its own copies, and waits for it
//! as every Windows hand-off does (`handoff/windows.rs`). The port never
//! closes, so a hub monitor that dials during the restart waits in the
//! listener's queue for the new relay, and no second relay can start in the
//! home in between.
//!
//! The limit (#1742): a handle list names only inheritable handles, so the
//! two are inheritable in the old relay from just before it starts the new
//! one until it closes its copies just after. A program another thread
//! started in that moment, with inheritance on and no handle list of its
//! own, would get them too. The relay's own code starts no other program.
//!
//! - [`Handover::replace`] starts the new relay with both, names them in its
//!   environment as [`VARIABLE`], and waits for it.
//! - [`Handover::take`] takes them in the new relay, once each has proved to
//!   be what it is named as, and keeps any program it starts from them.

use crate::{
    home_lock::Held,
    link_socket::LinkListener,
    pty::{Attributes, check, command_line, started, wide},
};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io,
    mem::ManuallyDrop,
    net::TcpListener,
    os::windows::io::{AsRawHandle, AsRawSocket, FromRawHandle, FromRawSocket, RawHandle},
    path::Path,
    process::Command,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation, TRUE},
    Networking::WinSock::{WSADATA, WSAStartup},
    System::{
        Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
        Threading::{
            CREATE_UNICODE_ENVIRONMENT, CreateProcessW, EXTENDED_STARTUPINFO_PRESENT,
            GetExitCodeProcess, INFINITE, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
            STARTF_USESTDHANDLES, STARTUPINFOEXW, WaitForSingleObject,
        },
    },
};

/// The environment variable that names the handed-over handles: each
/// listener's, then the lock's, each in decimal, a comma between each two.
pub const VARIABLE: &str = "CLIMON2_RELAY_HANDOVER";

/// A relay's listeners and its home's lock, on their way to the relay that
/// takes its place.
#[derive(Debug)]
pub struct Handover {
    listeners: Vec<LinkListener>,
    lock: Held,
}

impl Handover {
    pub fn new(listeners: Vec<LinkListener>, lock: Held) -> Self {
        Self { listeners, lock }
    }

    pub fn into_parts(self) -> (Vec<LinkListener>, Held) {
        (self.listeners, self.lock)
    }

    /// Starts `command`'s program in this console, with this process's
    /// environment and the variables set on `command`, handing it the
    /// listener and the lock and naming them as [`VARIABLE`]; closes this
    /// process's copies; then waits for it as a hand-off waits for its child
    /// and exits with its status. Returns only the reason it could not start
    /// the program: both are closed then, and nothing falls back.
    pub fn replace(self, mut command: Command) -> io::Error {
        if let Err(error) = crate::handoff::wait_through_console_events() {
            return error;
        }
        let sockets: Vec<_> = self
            .listeners
            .into_iter()
            .map(LinkListener::into_socket)
            .collect();
        let lock = self.lock.into_file();
        let handed: Vec<RawHandle> = sockets
            .iter()
            .map(|socket| socket.as_raw_socket() as RawHandle)
            .chain([lock.as_raw_handle()])
            .collect();
        command.env(VARIABLE, value(&handed));
        let child = handed
            .iter()
            .try_for_each(|handle| inheritable(*handle, true))
            .and_then(|()| create(&command, &handed));
        drop((sockets, lock));
        match child {
            Ok(process) => crate::process::exit(waited(&process)),
            Err(error) => error,
        }
    }

    /// The hand-over `value`, [`VARIABLE`]'s value, names: a listening TCP
    /// socket, then a handle open on the lock file at `lock` while its lock
    /// is held. Neither handle is passed to a program this process starts
    /// later. A value that names anything else is an error, and leaves every
    /// handle it named open and untouched.
    pub fn take(value: &OsStr, lock: &Path) -> io::Result<Self> {
        let (listeners, held) = named(value)?;
        // A handed socket is checked through Winsock, which nothing in a new
        // process has started yet.
        started_winsock()?;
        let (sockets, file) = checked(&listeners, held, lock)?;
        Self::kept(sockets, file)
    }

    /// The hand-over of `sockets` and `file`, once all have proved to be
    /// what they are named as: no program this process starts later gets
    /// any.
    fn kept(sockets: Vec<TcpListener>, file: File) -> io::Result<Self> {
        inheritable(file.as_raw_handle(), false)?;
        let lock = Held::from_handed(file);
        let mut listeners = Vec::new();
        for socket in sockets {
            inheritable(socket.as_raw_socket() as RawHandle, false)?;
            listeners.push(LinkListener::from_handed(socket)?);
        }
        Ok(Self { listeners, lock })
    }
}

/// The handed `listeners` and `held` handles, owned, once each of the
/// first has proved to be a listening socket and the second an open of the
/// lock file at `lock` while its lock is held. Any refused leaves all open.
fn checked(
    listeners: &[RawHandle],
    held: RawHandle,
    lock: &Path,
) -> io::Result<(Vec<TcpListener>, File)> {
    // The relay that restarted handed every handle to this process. Each
    // stays unowned, so open, until all have proved to be what they are
    // named as.
    let (sockets, file) = unsafe {
        let sockets: Vec<_> = listeners
            .iter()
            .map(|listener| ManuallyDrop::new(TcpListener::from_raw_socket(*listener as u64)))
            .collect();
        (sockets, ManuallyDrop::new(File::from_raw_handle(held)))
    };
    for socket in &sockets {
        LinkListener::check_handed(socket)?;
    }
    Held::check_handed(&file, lock)?;
    Ok((
        sockets.into_iter().map(ManuallyDrop::into_inner).collect(),
        ManuallyDrop::into_inner(file),
    ))
}

/// Starts Winsock for this process; it stays started.
fn started_winsock() -> io::Result<()> {
    let mut data = WSADATA::default();
    // Version 2.2, which every Windows has; the call fills `data`.
    match unsafe { WSAStartup(0x0202, &mut data) } {
        0 => Ok(()),
        code => Err(io::Error::from_raw_os_error(code)),
    }
}

/// [`VARIABLE`]'s value for `handed`: each listener's handle, then the
/// lock's.
fn value(handed: &[RawHandle]) -> String {
    let numbers: Vec<_> = handed
        .iter()
        .map(|handle| (*handle as usize).to_string())
        .collect();
    numbers.join(",")
}

/// Whether a program this process starts with inheritance on gets `handle`.
fn inheritable(handle: RawHandle, inherit: bool) -> io::Result<()> {
    let flag = [0, HANDLE_FLAG_INHERIT][usize::from(inherit)];
    // The handle is open; only its inheritance flag changes.
    check(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, flag) })
}

/// The listeners' and the lock's handles `value` names; a value that names
/// no listener and lock is invalid input.
fn named(value: &OsStr) -> io::Result<(Vec<RawHandle>, RawHandle)> {
    handles(value).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{VARIABLE} does not name a listener and a lock: {value:?}"),
        )
    })
}

/// The listeners' and the lock's handles in `value`: at least two numbers
/// that are not zero, none twice, a comma between each two, the lock's last.
fn handles(value: &OsStr) -> Option<(Vec<RawHandle>, RawHandle)> {
    crate::handover_value::listeners_and_lock(value, handle_number).map(as_handles)
}

/// A handle's number: not zero.
fn handle_number(text: &str) -> Option<usize> {
    text.parse().ok().filter(|number| *number != 0)
}

/// The listeners' and the lock's numbers as handles.
fn as_handles((listeners, lock): (Vec<usize>, usize)) -> (Vec<RawHandle>, RawHandle) {
    (listeners.into_iter().map(handle).collect(), handle(lock))
}

/// The handle `number` names.
fn handle(number: usize) -> RawHandle {
    number as RawHandle
}

/// Starts `command`'s program in this console with inheritance limited to
/// `handed` and the standard handles; the new process, running.
fn create(
    command: &Command,
    handed: &[RawHandle],
) -> io::Result<std::os::windows::io::OwnedHandle> {
    let program = Path::new(command.get_program());
    let mut line = command_line(std::iter::once(program.as_os_str()).chain(command.get_args()));
    let environment = environment(command);
    let standard = standard();
    let inherited = inherited(handed, standard)?;
    let mut attributes = handle_list(&inherited)?;
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    [
        startup.StartupInfo.hStdInput,
        startup.StartupInfo.hStdOutput,
        startup.StartupInfo.hStdError,
    ] = standard.map(|handle| handle as HANDLE);
    startup.lpAttributeList = attributes.list();
    let mut information = PROCESS_INFORMATION::default();
    // NUL-terminated program and mutable command line, a double-NUL-
    // terminated UTF-16 environment and the extended startup information;
    // the handle list holds open inheritable handles.
    check(unsafe {
        CreateProcessW(
            wide(program.as_os_str()).as_ptr(),
            line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            TRUE,
            CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            environment.as_ptr().cast(),
            ptr::null(),
            &startup.StartupInfo,
            &mut information,
        )
    })?;
    let (process, _thread, _pid) = started(information);
    Ok(process)
}

/// The handles the new program gets: `handed`, then each of `standard`
/// that is open and not already among them, made inheritable.
fn inherited(handed: &[RawHandle], standard: [RawHandle; 3]) -> io::Result<Vec<RawHandle>> {
    let mut inherited: Vec<RawHandle> = handed.to_vec();
    for handle in standard.into_iter().filter(|handle| usable(*handle)) {
        if !inherited.contains(&handle) {
            inheritable(handle, true)?;
            inherited.push(handle);
        }
    }
    Ok(inherited)
}

/// Whether `handle` is a standard handle a process has: one that is set.
fn usable(handle: RawHandle) -> bool {
    !handle.is_null() && handle != INVALID_HANDLE_VALUE
}

/// An attribute list whose handle list is `inherited`, which must stay as
/// it is until the process is created.
fn handle_list(inherited: &[RawHandle]) -> io::Result<Attributes> {
    let mut attributes = Attributes::new(1)?;
    attributes.update(
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        inherited.as_ptr().cast(),
        size_of_val(inherited),
    )?;
    Ok(attributes)
}

/// This process's standard input, output and error handles.
fn standard() -> [RawHandle; 3] {
    let mut handles = [ptr::null_mut(); 3];
    for (handle, which) in
        handles
            .iter_mut()
            .zip([STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE])
    {
        // Reading a standard handle has no preconditions.
        *handle = unsafe { GetStdHandle(which) };
    }
    handles
}

/// This process's environment with the variables set on `command` over it,
/// as a UTF-16 block; the extra NULs end it even when it is empty.
fn environment(command: &Command) -> Vec<u16> {
    let mut variables: Vec<(OsString, Option<OsString>)> = std::env::vars_os()
        .map(|(name, value)| (name, Some(value)))
        .collect();
    for (name, value) in command.get_envs() {
        variables.retain(|(kept, _)| !kept.eq_ignore_ascii_case(name));
        variables.push((name.to_owned(), value.map(OsStr::to_owned)));
    }
    let mut block = Vec::new();
    for (name, value) in variables {
        if let Some(value) = value {
            let entry = [name.as_os_str(), OsStr::new("="), &value].join(OsStr::new(""));
            block.extend(wide(&entry));
        }
    }
    block.extend([0u16, 0u16]);
    block
}

/// The status `process` ends with, all 32 bits of it, once it has ended.
fn waited(process: &std::os::windows::io::OwnedHandle) -> u32 {
    // The handle is open with the access CreateProcessW grants.
    unsafe { WaitForSingleObject(process.as_raw_handle(), INFINITE) };
    let mut status = 0u32;
    // As above; the call writes one u32.
    unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut status) };
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_names_listeners_and_a_lock_that_are_not_zero() {
        let named = |text: &str| {
            handles(OsStr::new(text)).map(|(listeners, lock)| {
                let listeners: Vec<_> = listeners.iter().map(|handle| *handle as usize).collect();
                (listeners, lock as usize)
            })
        };
        assert_eq!(named("4,8"), Some((vec![4], 8)));
        assert_eq!(named("1180,2724"), Some((vec![1180], 2724)));
        assert_eq!(named("4,8,12"), Some((vec![4, 8], 12)));
        for refused in [
            "", "4", "4,", ",8", "4;8", "0,8", "4,0", "a,8", "-4,8", "4,4", "4,8,4",
        ] {
            assert_eq!(named(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn a_value_is_the_handles_in_decimal() {
        assert_eq!(value(&[1180 as RawHandle, 2724 as RawHandle]), "1180,2724");
        assert_eq!(
            value(&[4 as RawHandle, 1180 as RawHandle, 2724 as RawHandle]),
            "4,1180,2724"
        );
        let error = named(OsStr::new("x")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert!(error.to_string().starts_with(VARIABLE), "{error}");
    }

    #[test]
    fn the_environment_is_this_processs_with_the_commands_over_it() {
        let mut command = Command::new("x");
        command.env("CLIMON2_TEST_HANDOVER_SET", "yes");
        command.env_remove("PATH");
        let block = String::from_utf16_lossy(&environment(&command));
        let entries: Vec<&str> = block.split('\0').collect();
        assert!(
            entries.contains(&"CLIMON2_TEST_HANDOVER_SET=yes"),
            "{block}"
        );
        assert!(
            !entries
                .iter()
                .any(|entry| entry.to_ascii_uppercase().starts_with("PATH="))
        );
        let windir = std::env::var("SystemRoot").unwrap();
        let wanted = format!("SYSTEMROOT={}", windir.to_ascii_uppercase());
        assert!(
            entries
                .iter()
                .any(|entry| entry.to_ascii_uppercase() == wanted),
            "{block}"
        );
        assert!(block.ends_with("\0\0"));
    }

    /// Whether a program started later inherits the open `handle`.
    fn inherits(handle: RawHandle) -> bool {
        let mut flags = 0u32;
        // The handle is open; the call writes one u32.
        unsafe { windows_sys::Win32::Foundation::GetHandleInformation(handle, &mut flags) };
        flags & HANDLE_FLAG_INHERIT != 0
    }

    /// A file this test opens, which no program inherits.
    fn opened() -> File {
        File::open(std::env::current_exe().unwrap()).unwrap()
    }

    #[test]
    fn inheritance_is_set_and_cleared() {
        let file = opened();
        inheritable(file.as_raw_handle(), true).unwrap();
        assert!(inherits(file.as_raw_handle()));
        inheritable(file.as_raw_handle(), false).unwrap();
        assert!(!inherits(file.as_raw_handle()));
    }

    /// A taken hand-over keeps both its listener and its lock from every
    /// program the new relay starts.
    #[test]
    fn a_kept_hand_over_is_inherited_by_no_later_program() {
        let socket = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let file = opened();
        let handles = [socket.as_raw_socket() as RawHandle, file.as_raw_handle()];
        for handle in handles {
            inheritable(handle, true).unwrap();
        }
        let kept = Handover::kept(vec![socket], file).unwrap();
        for handle in handles {
            assert!(!inherits(handle));
        }
        drop(kept);
    }

    /// The new relay gets the handed handles, then each standard handle
    /// that is set, once, and only those it adds are made inheritable.
    #[test]
    fn a_new_relay_inherits_the_handed_handles_and_each_set_standard_one_once() {
        let files: Vec<File> = (0..4).map(|_| opened()).collect();
        let [a, b, c, d] = [0, 1, 2, 3].map(|index| files[index].as_raw_handle());
        let handed = [a, b];
        let unset = [ptr::null_mut(), INVALID_HANDLE_VALUE];
        assert_eq!(
            inherited(&handed, [c, unset[0], unset[1]]).unwrap(),
            [a, b, c]
        );
        assert!(inherits(c));
        assert_eq!(inherited(&handed, [a, d, d]).unwrap(), [a, b, d]);
        assert!(!inherits(a));
        assert!(inherits(d));
        assert_eq!(inherited(&handed, [unset[1], unset[0], b]).unwrap(), [a, b]);
    }
}
