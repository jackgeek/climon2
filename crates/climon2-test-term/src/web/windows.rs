//! How a test runs a web monitor on Windows, the console events that stop
//! it, and a process's internet sockets, from the system's own tables.
//!
//! The web monitor runs in a console of its own that is never shown, so an
//! event sent there reaches it, the launcher and the CLI and nothing of the
//! test's. A process sends events to its own console alone, so the test
//! binary is run once more, as [`console_interrupter!`], to join that
//! console and send one.
//!
//! [`console_interrupter!`]: crate::console_interrupter
use super::Held;
use std::{
    ffi::c_void,
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    os::windows::process::CommandExt as _,
    process::Command,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP_STATE_LISTEN, MIB_TCP6ROW_OWNER_PID,
        MIB_TCPROW_OWNER_PID, MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL,
        UDP_TABLE_OWNER_PID,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
    System::{
        Console::{
            AttachConsole, CTRL_BREAK_EVENT, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent,
            SetConsoleCtrlHandler,
        },
        Threading::CREATE_NO_WINDOW,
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

/// Set in the copy of the test binary that sends an event: `<pid> <event>`.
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
    let sent = Command::new(std::env::current_exe().expect("this test binary"))
        .args(crate::fixture_args(INTERRUPTER))
        .env(ASKED, format!("{pid} {event}"))
        .output()
        .expect("run the interrupter");
    let said = String::from_utf8_lossy(&sent.stdout);
    assert!(
        sent.status.success() && said.contains("1 passed"),
        "the interrupter, which console_interrupter! declares: {sent:?}"
    );
}

/// In the copy that [`send`] starts: joins the console of the process it is
/// asked for and sends every process there the event, which it ignores
/// itself.
///
/// # Panics
///
/// When it cannot join the console or send the event.
pub fn interrupter() {
    let Ok(asked) = std::env::var(ASKED) else {
        return;
    };
    let (pid, event) = asked.split_once(' ').expect("a process and an event");
    let pid: u32 = pid.parse().expect("a process ID");
    let event: u32 = event.parse().expect("an event");
    // Console calls with no pointers but a handler that lives as long as
    // the process.
    unsafe {
        FreeConsole();
        assert_ne!(
            AttachConsole(pid),
            0,
            "{pid}: {}",
            io::Error::last_os_error()
        );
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

pub(super) fn listeners(pid: u32) -> Vec<SocketAddr> {
    let all = tcp().unwrap_or_else(|error| panic!("the TCP table: {error}"));
    all.into_iter()
        .filter(|row| row.pid == pid && row.listens)
        .map(|row| row.held.local)
        .collect()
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
    listens: bool,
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
        Row { pid, listens, held }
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
        listens: false,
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
