//! How a test runs a web monitor on Windows, the console events that stop
//! it, and a process's internet sockets, from the system's own tables.
//!
//! The web monitor runs in a console of its own that is never shown, so an
//! event sent there reaches it, the launcher and the CLI and nothing of the
//! test's. A process sends events to its own console alone, so the test
//! binary is run once more, as [`console_interrupter!`], to join that
//! console and send one, or to look at the keys that wait there.
//!
//! [`console_interrupter!`]: crate::console_interrupter
use super::Held;
use crate::{Terminal, held::Object};
use std::{
    collections::BTreeSet,
    ffi::c_void,
    fs::{File, OpenOptions},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    os::windows::{
        io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle},
        process::CommandExt as _,
    },
    process::{Command, ExitStatus},
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, HANDLE, INVALID_HANDLE_VALUE, NO_ERROR},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP_STATE_LISTEN, MIB_TCP6ROW_OWNER_PID,
        MIB_TCPROW_OWNER_PID, MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL,
        UDP_TABLE_OWNER_PID,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
    System::{
        Console::{
            AttachConsole, CTRL_BREAK_EVENT, CTRL_C_EVENT, ENABLE_LINE_INPUT, FreeConsole,
            GenerateConsoleCtrlEvent, GetConsoleMode, INPUT_RECORD, KEY_EVENT, PeekConsoleInputW,
            SetConsoleCtrlHandler,
        },
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        Threading::{
            CREATE_NO_WINDOW, OpenThread, ResumeThread, SuspendThread, THREAD_SUSPEND_RESUME,
        },
    },
};

/// A console event that a program can send. The others, a console that
/// closes, a sign-out and a shutdown, come from the system.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Signal {
    CtrlC,
    CtrlBreak,
}

/// What Ctrl+C sends.
pub const INTERRUPT: Signal = Signal::CtrlC;

/// What stops a web monitor that a test only wants gone, and the status it
/// then ends with: Windows has no termination signal, and no 143.
pub const STOP: (Signal, i32) = (Signal::CtrlC, 130);

/// What a user types on an empty line to end a console's input: Ctrl+Z,
/// and then Enter.
pub const END_OF_INPUT: &[u8] = b"\x1a\r";

/// Gives `command` a console of its own that is never shown, in which
/// Ctrl+C is heard.
pub(super) fn prepared(command: &mut Command) {
    // A process that ignores Ctrl+C hands that on to every process it
    // starts, and what started this test may. With no handler named, the
    // call only ends the ignoring.
    let heard = unsafe { SetConsoleCtrlHandler(None, 0) };
    assert_ne!(heard, 0, "hear Ctrl+C: {}", io::Error::last_os_error());
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Whether the state file's process `named`, which it did not name before
/// the test started the launcher, is the web monitor. Its process is not
/// the launcher's own, and nothing else starts one in the test's home.
pub(super) fn started(child: u32, named: u32) -> bool {
    named != child
}

/// The name of the test function that
/// [`console_interrupter!`](crate::console_interrupter) declares.
const INTERRUPTER: &str = "climon2_console_interrupter";

/// Set in the copy of the test binary that joins a console: `<pid> event
/// <event>`, `<pid> holds <keys>` or `<pid> raw 0`.
const ASKED: &str = "CLIMON2_TEST_CONSOLE_EVENT_TO";

/// Declares, in a test binary, the copy of it that sends the console of a
/// web monitor an event ([`WebMonitor::signal`]). Run as an ordinary test
/// it does nothing.
///
/// [`WebMonitor::signal`]: crate::web::WebMonitor::signal
#[macro_export]
macro_rules! console_interrupter {
    () => {
        #[test]
        fn climon2_console_interrupter() {
            $crate::web::interrupter();
        }
    };
}

/// Sends `signal` to every process of the console that `pid` runs in.
pub(super) fn send(pid: u32, signal: Signal) {
    let event = match signal {
        Signal::CtrlC => CTRL_C_EVENT,
        Signal::CtrlBreak => CTRL_BREAK_EVENT,
    };
    joining(pid, &format!("event {event}"));
}

/// Returns once `keys` keys wait unread in the console of `terminal`'s
/// command.
pub(super) fn holds(terminal: &Terminal, keys: usize) {
    joining(terminal.pid(), &format!("holds {keys}"));
}

/// Returns once the console of `terminal`'s command gives its keys as they
/// are typed, and no longer line by line.
pub(crate) fn reads_raw(terminal: &Terminal) {
    joining(terminal.pid(), "raw 0");
}

/// Runs the copy of the test binary that joins the console of the process
/// `pid` and does `what` there.
fn joining(pid: u32, what: &str) {
    let done = Command::new(std::env::current_exe().expect("this test binary"))
        .args(crate::fixture_args(INTERRUPTER))
        .env(ASKED, format!("{pid} {what}"))
        .output()
        .expect("run the interrupter");
    let said = String::from_utf8_lossy(&done.stdout);
    assert!(
        done.status.success() && said.contains("1 passed"),
        "the interrupter, which console_interrupter! declares: {done:?}"
    );
}

/// In the copy that [`joining`] starts: joins the console of the process it
/// is asked for, and sends every process there the event or waits for the
/// keys to be there.
///
/// # Panics
///
/// When it cannot join the console or do what it is asked.
pub fn interrupter() {
    let Ok(asked) = std::env::var(ASKED) else {
        return;
    };
    let asked: Vec<&str> = asked.split(' ').collect();
    let [pid, what, number] = asked[..] else {
        panic!("not a process and what to do: {asked:?}");
    };
    let pid: u32 = pid.parse().expect("a process ID");
    // A console call with no pointers.
    unsafe { FreeConsole() };
    // A process that was just started joins its console a moment later.
    crate::give_up::wait_for(&format!("process {pid} to have a console"), || {
        // A console call with no pointers.
        (unsafe { AttachConsole(pid) } != 0).then_some(())
    });
    match what {
        "event" => interrupt(number.parse().expect("an event")),
        "holds" => await_keys(number.parse().expect("a number of keys")),
        "raw" => await_raw(),
        other => panic!("nothing is called {other}"),
    }
}

/// The input of this process's console.
fn console_input() -> File {
    let input = OpenOptions::new().read(true).write(true).open("CONIN$");
    input.expect("the console's input")
}

/// Waits until this process's console reads no lines.
fn await_raw() {
    let input = console_input();
    crate::give_up::wait_for("the console to be raw", || {
        let mut mode = 0;
        // An open console handle, and room for its mode.
        let looked = unsafe { GetConsoleMode(input.as_raw_handle(), &mut mode) };
        assert_ne!(looked, 0, "{}", io::Error::last_os_error());
        (mode & ENABLE_LINE_INPUT == 0).then_some(())
    });
}

/// Waits until `keys` keys that type a character wait in this process's
/// console, and takes none.
fn await_keys(keys: usize) {
    let input = console_input();
    crate::give_up::wait_for("the console to hold the keys", || {
        let mut records = vec![INPUT_RECORD::default(); 256];
        let mut count = 0;
        // Room for as many records as the call is told, of which it writes
        // `count`.
        let looked = unsafe {
            PeekConsoleInputW(input.as_raw_handle(), records.as_mut_ptr(), 256, &mut count)
        };
        assert_ne!(looked, 0, "{}", io::Error::last_os_error());
        records.truncate(count as usize);
        (records.iter().filter(|record| types(record)).count() >= keys).then_some(())
    });
}

/// Whether `record` is a key that went down and types a character.
fn types(record: &INPUT_RECORD) -> bool {
    // A key record's active member is its key event.
    u32::from(record.EventType) == KEY_EVENT
        && unsafe {
            record.Event.KeyEvent.bKeyDown != 0 && record.Event.KeyEvent.uChar.UnicodeChar != 0
        }
}

/// Sends every process of this process's console `event`, which it ignores
/// itself.
fn interrupt(event: u32) {
    // A handler that lives as long as the process.
    unsafe {
        assert_ne!(SetConsoleCtrlHandler(Some(ignored), 1), 0);
        assert_ne!(GenerateConsoleCtrlEvent(event, 0), 0);
    }
    // This process hears the event too. Once it has, the event was sent.
    crate::give_up::wait_for("the console event", || {
        HEARD.load(Ordering::SeqCst).then_some(())
    });
}

/// Whether [`ignored`] has handled an event in this process.
static HEARD: AtomicBool = AtomicBool::new(false);

/// Handles every console event by doing nothing, and notes that one came.
unsafe extern "system" fn ignored(_event: u32) -> i32 {
    HEARD.store(true, Ordering::SeqCst);
    1
}

/// Ends the web monitor's process `pid`. The CLI and the launcher, which
/// wait for it, then end by themselves.
pub(super) fn end(pid: u32) {
    crate::end_process(pid);
}

/// Suspends every thread of the process `pid`, each once, until [`thaw`].
/// A thread that one of them started meanwhile is found at the next look.
pub(super) fn freeze(pid: u32) {
    let mut suspended = BTreeSet::new();
    loop {
        let all = threads(pid);
        assert!(!all.is_empty(), "process {pid} has no threads");
        let new: Vec<u32> = all.difference(&suspended).copied().collect();
        if new.is_empty() {
            return;
        }
        for thread in new {
            // The handle is open with suspend access.
            on_thread(thread, |handle| unsafe { SuspendThread(handle) });
            suspended.insert(thread);
        }
    }
}

/// Resumes every thread that [`freeze`] suspended in the process `pid`.
pub(super) fn thaw(pid: u32) {
    for thread in threads(pid) {
        // The handle is open with resume access.
        on_thread(thread, |handle| unsafe { ResumeThread(handle) });
    }
}

/// Does `act` to the thread `thread`, unless it has ended.
fn on_thread(thread: u32, act: impl FnOnce(HANDLE) -> u32) {
    let handle = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, thread) };
    if !handle.is_null() {
        // A new handle that nothing else owns.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        act(handle.as_raw_handle());
    }
}

/// The threads of the process `pid`.
fn threads(pid: u32) -> BTreeSet<u32> {
    let all = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    assert_ne!(all, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
    // A new handle that nothing else owns.
    let all = unsafe { OwnedHandle::from_raw_handle(all) };
    let mut entry = THREADENTRY32 {
        dwSize: u32::try_from(size_of::<THREADENTRY32>()).expect("its size"),
        ..THREADENTRY32::default()
    };
    let mut threads = BTreeSet::new();
    // The snapshot is open, and `entry` says its own size.
    let mut more = unsafe { Thread32First(all.as_raw_handle(), &mut entry) };
    while more != 0 {
        if entry.th32OwnerProcessID == pid {
            threads.insert(entry.th32ThreadID);
        }
        more = unsafe { Thread32Next(all.as_raw_handle(), &mut entry) };
    }
    threads
}

pub(super) fn kill(pid: u32) {
    crate::end_process(pid);
}

pub(super) fn was_killed(status: ExitStatus) -> bool {
    status.code() == Some(1)
}

/// Where the sockets listen that the process `pid` has a handle on. The
/// system's TCP table names the process that made a socket, which is another
/// one once a web monitor that restarted handed its listeners over.
pub(super) fn listeners(pid: u32) -> Vec<SocketAddr> {
    let held = crate::held::files(pid);
    let objects = held.iter().map(crate::held::object);
    let mut listeners: Vec<SocketAddr> = objects
        .filter_map(|object| match object {
            Object::Listener(address) => Some(address),
            _ => None,
        })
        .collect();
    listeners.sort();
    listeners
}

/// Every internet socket that `pid` holds. The tables name each socket's
/// process, so none is left open.
///
/// # Errors
///
/// When the system does not give a table.
pub(super) fn held(pid: u32) -> io::Result<Option<Vec<Held>>> {
    let all = tcp()?.into_iter().chain(udp()?);
    let mut held: Vec<Held> = all
        .filter(|row| row.pid == pid)
        .map(|row| row.held)
        .collect();
    held.sort_by_key(|held| (held.local, held.remote));
    Ok(Some(held))
}

/// One socket of a table.
struct Row {
    pid: u32,
    held: Held,
}

/// Every TCP socket of the machine.
fn tcp() -> io::Result<Vec<Row>> {
    let listens = |state: u32| state == MIB_TCP_STATE_LISTEN as u32;
    let fourth = table::<MIB_TCPROW_OWNER_PID>(|to, size| unsafe {
        let all = TCP_TABLE_OWNER_PID_ALL;
        GetExtendedTcpTable(to, size, 0, u32::from(AF_INET), all, 0)
    })?;
    let sixth = table::<MIB_TCP6ROW_OWNER_PID>(|to, size| unsafe {
        let all = TCP_TABLE_OWNER_PID_ALL;
        GetExtendedTcpTable(to, size, 0, u32::from(AF_INET6), all, 0)
    })?;
    let fourth = fourth.into_iter().map(|row| {
        let local = address(v4(row.dwLocalAddr), row.dwLocalPort);
        let remote = address(v4(row.dwRemoteAddr), row.dwRemotePort);
        (row.dwOwningPid, listens(row.dwState), local, remote)
    });
    let sixth = sixth.into_iter().map(|row| {
        let local = address(v6(row.ucLocalAddr), row.dwLocalPort);
        let remote = address(v6(row.ucRemoteAddr), row.dwRemotePort);
        (row.dwOwningPid, listens(row.dwState), local, remote)
    });
    let row = |(pid, listens, local, remote): (u32, bool, SocketAddr, SocketAddr)| {
        // A socket that is not connected has the address of all zeros.
        let remote = Some(remote).filter(|remote| !listens && !remote.ip().is_unspecified());
        let held = Held { local, remote };
        Row { pid, held }
    };
    Ok(fourth.chain(sixth).map(row).collect())
}

/// Every UDP socket of the machine. The system does not say what one is
/// connected to.
fn udp() -> io::Result<Vec<Row>> {
    let fourth = table::<MIB_UDPROW_OWNER_PID>(|to, size| unsafe {
        GetExtendedUdpTable(to, size, 0, u32::from(AF_INET), UDP_TABLE_OWNER_PID, 0)
    })?;
    let sixth = table::<MIB_UDP6ROW_OWNER_PID>(|to, size| unsafe {
        GetExtendedUdpTable(to, size, 0, u32::from(AF_INET6), UDP_TABLE_OWNER_PID, 0)
    })?;
    let fourth = fourth.into_iter().map(|row| {
        let local = address(v4(row.dwLocalAddr), row.dwLocalPort);
        (row.dwOwningPid, local)
    });
    let sixth = sixth.into_iter().map(|row| {
        let local = address(v6(row.ucLocalAddr), row.dwLocalPort);
        (row.dwOwningPid, local)
    });
    let row = |(pid, local)| Row {
        pid,
        held: Held {
            local,
            remote: None,
        },
    };
    Ok(fourth.chain(sixth).map(row).collect())
}

/// An IPv4 address as a table has it: its four bytes in order.
fn v4(address: u32) -> IpAddr {
    Ipv4Addr::from(address.to_ne_bytes()).into()
}

fn v6(address: [u8; 16]) -> IpAddr {
    Ipv6Addr::from(address).into()
}

/// `ip` at `port`, which a table has in the first two bytes of its field,
/// the high one first.
fn address(ip: IpAddr, port: u32) -> SocketAddr {
    let [high, low, ..] = port.to_ne_bytes();
    SocketAddr::new(ip, u16::from_be_bytes([high, low]))
}

/// The rows of a table that `read` writes to the memory it is given, whose
/// size in bytes it is told and says: a count, and then as many rows. A
/// table that has grown since its size was asked is asked for again.
fn table<Row: Copy>(read: impl Fn(*mut c_void, *mut u32) -> u32) -> io::Result<Vec<Row>> {
    // Every row is made of 32-bit fields, and so aligned as the count is.
    assert_eq!(align_of::<Row>(), align_of::<u32>());
    let mut size = 0;
    let mut memory: Vec<u32> = Vec::new();
    loop {
        let to = if memory.is_empty() {
            ptr::null_mut()
        } else {
            memory.as_mut_ptr().cast()
        };
        match read(to, &mut size) {
            NO_ERROR if !memory.is_empty() => break,
            NO_ERROR | ERROR_INSUFFICIENT_BUFFER => {
                memory = vec![0; (size as usize).div_ceil(size_of::<u32>()).max(1)];
                size = u32::try_from(size_of_val(memory.as_slice())).expect("a table's size");
            }
            error => return Err(io::Error::from_raw_os_error(error as i32)),
        }
    }
    let rows = memory[0] as usize;
    let held = (memory.len() - 1) * size_of::<u32>() / size_of::<Row>();
    assert!(rows <= held, "{rows} rows in the room of {held}");
    // The call wrote `rows` whole rows after the count, inside the memory.
    let first = unsafe { memory.as_ptr().add(1).cast::<Row>() };
    Ok((0..rows).map(|at| unsafe { *first.add(at) }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_read_as_a_table_has_it() {
        let port = u32::from_ne_bytes([0x1c, 0x70, 0, 0]);
        let fourth = v4(u32::from_ne_bytes([127, 0, 0, 1]));
        assert_eq!(address(fourth, port).to_string(), "127.0.0.1:7280");
        let mut sixth = [0; 16];
        sixth[15] = 1;
        assert_eq!(address(v6(sixth), port).to_string(), "[::1]:7280");
    }
}
