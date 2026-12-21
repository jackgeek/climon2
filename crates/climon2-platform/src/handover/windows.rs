//! The hand-over seam on Windows (ADR 0003, ADR 0013 decision 5; spec #488,
//! #551): what a relay restarting for an upgrade gives the relay of the new
//! version, which it starts in the same console: its bound listener and its
//! home's lock. Windows cannot replace a running process, so the old relay
//! starts the new one and waits for it as every Windows hand-off does
//! (`handoff/windows.rs`). The port never closes, so a hub monitor that
//! dials during the restart waits in the listener's queue for the new
//! relay, and no second relay can start in the home in between.
//!
//! Only the new relay gets them (#1763). No process inherits them: in the
//! old relay, in the launcher and the CLI between the two, and in the new
//! relay, no handle to either can ever be inherited, so no other program
//! any of them starts holds the lock or a listener. The new relay takes
//! them from the old one itself:
//!
//! - [`Handover::replace`] names this process and its handles in the new
//!   relay's environment as [`VARIABLE`], starts it through a handle list
//!   that names only the console's standard handles, and waits for it.
//! - [`Handover::take`], in the new relay, copies each handle from the
//!   process the value names, once that has proved to be the relay that
//!   wrote it. Once each copy has proved to be what it is named as, it
//!   closes the old relay's handles, so the old relay holds nothing while
//!   it waits.
//!
//! The limits. A handle is copied with `DuplicateHandle`, which Winsock
//! follows only for a socket of a provider whose sockets are kernel
//! handles, as Windows' own TCP provider's are; inheritance had the same
//! limit, and a copy Winsock does not know is refused as not a listening
//! socket. The old relay must still run when the new one takes over: when
//! it has ended, the hand-over is refused and the new relay does not
//! start. And the new relay trusts its environment for the value, as it
//! does for everything else it reads there.

// Beside this file, not above it: a `#[path]` that climbs with `..` puts
// the unresolved path in the coverage report, where the gates find no test
// reaching the file.
#[path = "handles.windows.rs"]
mod handles;

use crate::{
    home_lock::Held,
    link_socket::LinkListener,
    windows::{Attributes, check, command_line, started, wide},
};
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io,
    net::TcpListener,
    os::windows::io::{AsRawHandle, OwnedHandle, RawHandle},
    path::Path,
    process::Command,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation},
    System::{
        Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
        Threading::{
            CREATE_UNICODE_ENVIRONMENT, CreateProcessW, EXTENDED_STARTUPINFO_PRESENT,
            GetExitCodeProcess, INFINITE, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
            STARTF_USESTDHANDLES, STARTUPINFOEXW, WaitForSingleObject,
        },
    },
};

/// The environment variable that names the hand-over: the process ID of
/// the relay that hands over, a colon, its start time in microseconds since
/// the Unix epoch, a colon, then its handles: each listener's, then the
/// lock's, a comma between each two. Every number is in decimal.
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

    /// Gives the listeners and the lock up to the program `command` runs,
    /// and to no other: `command`'s environment names this process and its
    /// handles as [`VARIABLE`], for that program to take. No handle is made
    /// inheritable, so no program this process starts gets one. This
    /// process no longer owns any of them: each stays open until the
    /// program takes it or this process ends.
    pub fn pass(self, command: &mut Command) -> io::Result<()> {
        let relay = std::process::id();
        let started = crate::process::start_time(relay)?
            .ok_or_else(|| io::Error::other("this process has no start time"))?;
        let handed = handles::given(self.listeners, self.lock);
        command.env(VARIABLE, value(relay, started, &handed));
        Ok(())
    }

    /// Starts `command`'s program in this console, with this process's
    /// environment and the variables set on `command`, having passed it the
    /// listeners and the lock ([`Self::pass`]); then waits for it as a
    /// hand-off waits for its child and exits with its status. Returns only
    /// the reason it could not start the program; nothing falls back.
    pub fn replace(self, mut command: Command) -> io::Error {
        if let Err(error) = crate::handoff::wait_through_console_events() {
            return error;
        }
        let child = self.pass(&mut command).and_then(|()| create(&command));
        match child {
            Ok(process) => crate::process::exit(waited(&process)),
            Err(error) => error,
        }
    }

    /// The hand-over `value`, [`VARIABLE`]'s value, names, taken from the
    /// relay it names: listening TCP sockets, then a handle open on the
    /// lock file at `lock` while its lock is held. That relay's own handles
    /// are closed, and no program this process starts later gets one. A
    /// value that names anything else, or a relay that no longer runs, is
    /// an error, and leaves every handle it named open and untouched.
    pub fn take(value: &OsStr, lock: &Path) -> io::Result<Self> {
        let named = named(value)?;
        let (sockets, file) = handles::taken(&named, lock)?;
        Self::kept(sockets, file)
    }

    /// The hand-over of `sockets` and `file`, once all have proved to be
    /// what they are named as.
    fn kept(sockets: Vec<TcpListener>, file: File) -> io::Result<Self> {
        let lock = Held::from_handed(file);
        let listeners = sockets
            .into_iter()
            .map(LinkListener::from_handed)
            .collect::<io::Result<_>>()?;
        Ok(Self { listeners, lock })
    }
}

/// What [`VARIABLE`] names: the relay that hands over, and its handles.
#[derive(Debug, PartialEq)]
struct Named {
    /// The relay's process ID.
    relay: u32,
    /// When the relay started, in microseconds since the Unix epoch.
    started: u64,
    /// The relay's handles on its listening sockets.
    listeners: Vec<usize>,
    /// The relay's handle on its home's lock file.
    lock: usize,
}

/// [`VARIABLE`]'s value for the process `relay` that started at `started`
/// and its `handed` handles: each listener's, then the lock's.
fn value(relay: u32, started: u64, handed: &[usize]) -> String {
    let numbers: Vec<_> = handed.iter().map(usize::to_string).collect();
    format!("{relay}:{started}:{}", numbers.join(","))
}

/// Lets the program this process starts through a handle list that names
/// `handle` get it.
fn inheritable(handle: RawHandle) -> io::Result<()> {
    // The handle is open; only its inheritance flag changes.
    check(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })
}

/// What `value` names; a value that names no relay, listener and lock is
/// invalid input.
fn named(value: &OsStr) -> io::Result<Named> {
    parsed(value).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{VARIABLE} does not name a listener and a lock: {value:?}"),
        )
    })
}

/// What `value` says: a process ID, a start time, then the listeners' and
/// the lock's handles, a colon between each two. The handles are at least
/// two numbers that are not zero, none twice, a comma between each two, the
/// lock's last.
fn parsed(value: &OsStr) -> Option<Named> {
    let [relay, started, handles] = fields(value)?;
    let (listeners, lock) =
        crate::handover_value::listeners_and_lock(OsStr::new(handles), handle_number)?;
    Some(Named {
        relay: relay.parse().ok()?,
        started: started.parse().ok()?,
        listeners,
        lock,
    })
}

/// The three fields of `value`, a colon between each two. The last holds
/// whatever follows the second colon, further colons included.
fn fields(value: &OsStr) -> Option<[&str; 3]> {
    let fields: Vec<&str> = value.to_str()?.splitn(3, ':').collect();
    fields.try_into().ok()
}

/// A handle's number: not zero.
fn handle_number(text: &str) -> Option<usize> {
    text.parse().ok().filter(|number| *number != 0)
}

/// Starts `command`'s program in this console with inheritance limited to
/// the standard handles; the new process, running.
fn create(command: &Command) -> io::Result<OwnedHandle> {
    let program = Path::new(command.get_program());
    let mut line = command_line(std::iter::once(program.as_os_str()).chain(command.get_args()));
    let environment = environment(command);
    let standard = standard();
    let inherited = inherited(standard)?;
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
    // the handle list holds open inheritable handles, and with none nothing
    // is inherited.
    check(unsafe {
        CreateProcessW(
            wide(program.as_os_str()).as_ptr(),
            line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            // With no handle to inherit there is no handle list to limit
            // inheritance, so it is off.
            i32::from(!inherited.is_empty()),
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

/// The handles the new program gets: each of `standard` that is set,
/// once, made inheritable.
fn inherited(standard: [RawHandle; 3]) -> io::Result<Vec<RawHandle>> {
    let mut inherited = Vec::new();
    for handle in standard.into_iter().filter(|handle| usable(*handle)) {
        if !inherited.contains(&handle) {
            inheritable(handle)?;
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
/// it is until the process is created; a list of no handles is left out,
/// since Windows takes none that is empty.
fn handle_list(inherited: &[RawHandle]) -> io::Result<Attributes> {
    let mut attributes = Attributes::new(1)?;
    if !inherited.is_empty() {
        attributes.update(
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
            inherited.as_ptr().cast(),
            size_of_val(inherited),
        )?;
    }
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
fn waited(process: &OwnedHandle) -> u32 {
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
    fn a_value_names_a_relay_and_its_listeners_and_lock() {
        let named = |text: &str| {
            parsed(OsStr::new(text))
                .map(|named| (named.relay, named.started, named.listeners, named.lock))
        };
        assert_eq!(named("7:9:4,8"), Some((7, 9, vec![4], 8)));
        assert_eq!(
            named("5120:1766300000000000:1180,2724"),
            Some((5120, 1_766_300_000_000_000, vec![1180], 2724))
        );
        assert_eq!(named("7:9:4,8,12"), Some((7, 9, vec![4, 8], 12)));
        for refused in [
            "",
            "4,8",
            "7:4,8",
            "7:9:",
            "7:9:4",
            "7:9:4,",
            "7:9:,8",
            "7:9:4;8",
            "7:9:0,8",
            "7:9:4,0",
            "7:9:a,8",
            "7:9:-4,8",
            "7:9:4,4",
            "7:9:4,8,4",
            "a:9:4,8",
            "7:b:4,8",
            "-7:9:4,8",
            "7:9:4,8:1",
            "7:9:1:4,8",
            ":9:4,8",
            "7::4,8",
        ] {
            assert_eq!(named(refused), None, "{refused:?}");
        }
    }

    /// A value has three fields; a colon past the second stays in the last,
    /// where no handle's number has one.
    #[test]
    fn a_value_has_three_fields_with_a_colon_between_each_two() {
        let fields = |text: &'static str| fields(OsStr::new(text));
        assert_eq!(fields("7:9:4,8"), Some(["7", "9", "4,8"]));
        assert_eq!(fields("::"), Some(["", "", ""]));
        assert_eq!(fields("7:9:4,8:1"), Some(["7", "9", "4,8:1"]));
        assert_eq!(fields("7:9"), None);
        assert_eq!(fields(""), None);
    }

    #[test]
    fn a_value_is_the_relay_its_start_and_the_handles_in_decimal() {
        assert_eq!(value(5120, 17, &[1180, 2724]), "5120:17:1180,2724");
        assert_eq!(value(1, 2, &[4, 1180, 2724]), "1:2:4,1180,2724");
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
    fn a_handle_is_made_inheritable() {
        let file = opened();
        assert!(!inherits(file.as_raw_handle()));
        inheritable(file.as_raw_handle()).unwrap();
        assert!(inherits(file.as_raw_handle()));
    }

    /// The new relay gets each standard handle that is set, once, made
    /// inheritable; with none set it inherits nothing.
    #[test]
    fn a_new_relay_inherits_each_set_standard_handle_once() {
        let files: Vec<File> = (0..2).map(|_| opened()).collect();
        let [a, b] = [0, 1].map(|index| files[index].as_raw_handle());
        let unset = [ptr::null_mut(), INVALID_HANDLE_VALUE];
        assert_eq!(inherited([a, unset[0], unset[1]]).unwrap(), [a]);
        assert!(inherits(a));
        assert!(!inherits(b));
        assert_eq!(inherited([a, b, b]).unwrap(), [a, b]);
        assert!(inherits(b));
        assert_eq!(inherited([unset[1], unset[0], unset[1]]).unwrap(), []);
        assert!(handle_list(&[]).is_ok());
        assert!(handle_list(&[a, b]).is_ok());
    }
}
