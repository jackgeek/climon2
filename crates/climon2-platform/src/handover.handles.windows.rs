//! The handles of a hand-over (`handover.windows.rs`, #1763): given up by
//! the relay that restarts, as numbers the new relay can name, and taken by
//! the new relay as copies it makes from that relay itself. No handle is
//! ever made inheritable, so no program either relay starts gets one.

use super::Named;
use crate::{home_lock::Held, link_socket::LinkListener, windows::giving::Giver};
use std::{
    fs::File,
    io,
    mem::ManuallyDrop,
    net::TcpListener,
    os::windows::io::{AsRawHandle, FromRawSocket, IntoRawHandle, IntoRawSocket, OwnedHandle},
    path::Path,
};
use windows_sys::Win32::Networking::WinSock::{WSADATA, WSAStartup};

/// The numbers of this process's handles on `listeners`, then on `lock`,
/// which it no longer owns: each stays open until the relay that is named
/// them closes it, or this process ends.
pub(super) fn given(listeners: Vec<LinkListener>, lock: Held) -> Vec<usize> {
    let mut handed: Vec<usize> = listeners
        .into_iter()
        .map(|listener| listener.into_socket().into_raw_socket() as usize)
        .collect();
    handed.push(lock.into_file().into_raw_handle() as usize);
    handed
}

/// What `named` names, taken from its relay: this process's own copies of
/// the relay's listening sockets and of its handle on the lock file at
/// `lock`, once the relay has proved to be the process `named` says and
/// each copy to be what it is named as. The relay's own handles are then
/// closed. Any refusal leaves them open and untouched.
pub(super) fn taken(named: &Named, lock: &Path) -> io::Result<(Vec<TcpListener>, File)> {
    let relay = named.relay.opened(super::VARIABLE)?;
    let copies = copies(&relay, named, lock)?;
    named
        .listeners
        .iter()
        .chain([&named.lock])
        .try_for_each(|handle| relay.closed(*handle))?;
    Ok(copies)
}

/// This process's own copies of what `named` names in `relay`: its
/// listening sockets and its handle on the lock file at `lock`, each once
/// it has proved to be what it is named as. `relay`'s own handles stay
/// open.
fn copies(relay: &Giver, named: &Named, lock: &Path) -> io::Result<(Vec<TcpListener>, File)> {
    // A handed socket is checked through Winsock, which nothing in a new
    // process has started yet.
    started_winsock()?;
    let sockets = named
        .listeners
        .iter()
        .map(|listener| relay.copied(*listener).and_then(socket))
        .collect::<io::Result<_>>()?;
    let file = File::from(relay.copied(named.lock)?);
    Held::check_handed(&file, lock)?;
    Ok((sockets, file))
}

/// The copied handle `copy` as a socket, once it has proved to be a
/// listening one. Until then it stays a handle, and is closed as one.
fn socket(copy: OwnedHandle) -> io::Result<TcpListener> {
    // This view of the handle never closes it.
    let view =
        ManuallyDrop::new(unsafe { TcpListener::from_raw_socket(copy.as_raw_handle() as u64) });
    LinkListener::check_handed(&view)?;
    // It has proved to be a socket, which now owns the handle.
    Ok(unsafe { TcpListener::from_raw_socket(copy.into_raw_handle() as u64) })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::{check, giving::Process};
    use std::os::windows::io::RawHandle;
    use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};

    /// This process, named as a relay that hands over `lock` alone.
    fn this_process(lock: usize) -> Named {
        Named {
            relay: Process::this().unwrap(),
            listeners: Vec::new(),
            lock,
        }
    }

    /// Whether a program started later inherits the open `handle`.
    fn inherits(handle: RawHandle) -> bool {
        let mut flags = 0u32;
        // The handle is open; the call writes one u32.
        check(unsafe { GetHandleInformation(handle, &mut flags) }).unwrap();
        flags & HANDLE_FLAG_INHERIT != 0
    }

    /// A file this test opens, which no program inherits.
    fn opened() -> File {
        File::open(std::env::current_exe().unwrap()).unwrap()
    }

    /// Handles given up stay open, are named listeners first and the lock
    /// last, and no program inherits any.
    #[test]
    fn handles_given_up_stay_open_and_are_inherited_by_no_program() {
        let folder = tempfile::tempdir().unwrap();
        let links = folder.path().join("links");
        crate::private::private_directory(&links).unwrap();
        let path = links.join("relay.lock");
        let crate::home_lock::Taken::Held(lock) = crate::home_lock::take(&path).unwrap() else {
            panic!("the lock is busy");
        };
        let listeners: Vec<_> = (0..2)
            .map(|_| crate::link_socket::listen("127.0.0.1:0".parse().unwrap()).unwrap())
            .collect();
        let addresses: Vec<_> = listeners
            .iter()
            .map(|listener| listener.local_address().unwrap())
            .collect();

        let handed = given(listeners, lock);

        assert_eq!(handed.len(), 3);
        for handle in &handed {
            assert!(!inherits(*handle as RawHandle));
        }
        let mut named = this_process(handed[2]);
        named.listeners = handed[..2].to_vec();
        let (sockets, _file) = taken(&named, &path).unwrap();
        let taken: Vec<_> = sockets
            .iter()
            .map(|socket| socket.local_addr().unwrap())
            .collect();
        assert_eq!(taken, addresses);
    }

    /// A handle that is not a listening socket is no socket.
    #[test]
    fn a_copy_that_is_not_a_listening_socket_is_refused() {
        started_winsock().unwrap();
        let error = socket(OwnedHandle::from(opened())).unwrap_err();
        assert!(
            error.to_string().contains("not a listening TCP socket"),
            "{error}"
        );
    }
}
