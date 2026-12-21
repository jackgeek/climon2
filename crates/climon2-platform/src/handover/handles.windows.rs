//! The handles of a hand-over (`handover/windows.rs`, #1763): given up by
//! the relay that restarts, as numbers the new relay can name, and taken by
//! the new relay as copies it makes from that relay itself. No handle is
//! ever made inheritable, so no program either relay starts gets one.

use super::Named;
use crate::{home_lock::Held, link_socket::LinkListener, windows::check};
use std::{
    fs::File,
    io,
    mem::ManuallyDrop,
    net::TcpListener,
    os::windows::io::{
        AsRawHandle, FromRawHandle, FromRawSocket, IntoRawHandle, IntoRawSocket, OwnedHandle,
        RawHandle,
    },
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS, DuplicateHandle, FALSE, HANDLE},
    Networking::WinSock::{WSADATA, WSAStartup},
    System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_DUP_HANDLE},
};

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
    let relay = relay(named)?;
    let copies = copies(&relay, named, lock)?;
    named
        .listeners
        .iter()
        .chain([&named.lock])
        .try_for_each(|handle| closed(&relay, *handle))?;
    Ok(copies)
}

/// This process's own copies of what `named` names in `relay`: its
/// listening sockets and its handle on the lock file at `lock`, each once
/// it has proved to be what it is named as. `relay`'s own handles stay
/// open.
fn copies(relay: &OwnedHandle, named: &Named, lock: &Path) -> io::Result<(Vec<TcpListener>, File)> {
    // A handed socket is checked through Winsock, which nothing in a new
    // process has started yet.
    started_winsock()?;
    let sockets = named
        .listeners
        .iter()
        .map(|listener| copied(relay, *listener).and_then(socket))
        .collect::<io::Result<_>>()?;
    let file = File::from(copied(relay, named.lock)?);
    Held::check_handed(&file, lock)?;
    Ok((sockets, file))
}

/// The relay `named` names, open for copying its handles, once it has
/// proved to be the process that started when `named` says. While it stays
/// open its process ID names no other process.
fn relay(named: &Named) -> io::Result<OwnedHandle> {
    // Opening a process by PID has no memory-safety preconditions.
    let process = unsafe { OpenProcess(PROCESS_DUP_HANDLE, FALSE, named.relay) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    // OpenProcess returned a new handle this call owns.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    if crate::process::start_time(named.relay)? != Some(named.started) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} does not name a running relay: process {}",
                super::VARIABLE,
                named.relay
            ),
        ));
    }
    Ok(process)
}

/// This process's own copy of `handle`, a handle of `relay`'s, which no
/// program inherits.
fn copied(relay: &OwnedHandle, handle: usize) -> io::Result<OwnedHandle> {
    let mut copy: HANDLE = ptr::null_mut();
    // `relay` is open for copying handles; the call writes one handle.
    // The access asked for is spelled `0u32`: a copy with the same access
    // ignores it, so any other value would be an equivalent mutant.
    check(unsafe {
        DuplicateHandle(
            relay.as_raw_handle(),
            handle as RawHandle,
            GetCurrentProcess(),
            &mut copy,
            0u32,
            FALSE,
            DUPLICATE_SAME_ACCESS,
        )
    })?;
    // DuplicateHandle returned a new handle this call owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(copy) })
}

/// Closes `handle`, a handle of `relay`'s, in `relay`.
fn closed(relay: &OwnedHandle, handle: usize) -> io::Result<()> {
    // With no target process the call only closes the source handle. The
    // access asked for is spelled `0u32`: with no copy made it is ignored,
    // so any other value would be an equivalent mutant.
    check(unsafe {
        DuplicateHandle(
            relay.as_raw_handle(),
            handle as RawHandle,
            ptr::null_mut(),
            ptr::null_mut(),
            0u32,
            FALSE,
            DUPLICATE_CLOSE_SOURCE,
        )
    })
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
    use windows_sys::Win32::Foundation::{
        GetHandleInformation, HANDLE_FLAG_INHERIT, SetHandleInformation,
    };

    /// This process, named as a relay that hands over `lock` alone.
    fn this_process(lock: usize) -> Named {
        let relay = std::process::id();
        Named {
            relay,
            started: crate::process::start_time(relay).unwrap().unwrap(),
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

    /// This process's own copy of a handle is a second handle on the same
    /// file that no program inherits, even when the first is inheritable;
    /// closing the first through its process leaves the copy open.
    /// `tests/handover_windows.rs` shows the first is closed.
    #[test]
    fn a_copy_is_inherited_by_no_program_and_outlives_the_handle_it_copies() {
        let handle = opened().into_raw_handle();
        // The handle is open; only its inheritance flag changes.
        check(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })
            .unwrap();
        let relay = relay(&this_process(handle as usize)).unwrap();
        let copy = copied(&relay, handle as usize).unwrap();
        assert_ne!(copy.as_raw_handle(), handle);
        assert!(!inherits(copy.as_raw_handle()));
        closed(&relay, handle as usize).unwrap();
        assert!(File::from(copy).metadata().is_ok());
    }

    /// A handle that is not a listening socket is no socket, and neither is
    /// a number that names no handle.
    #[test]
    fn a_copy_that_is_not_a_listening_socket_is_refused() {
        started_winsock().unwrap();
        let error = socket(OwnedHandle::from(opened())).unwrap_err();
        assert!(
            error.to_string().contains("not a listening TCP socket"),
            "{error}"
        );
        let relay = relay(&this_process(0)).unwrap();
        // A process holds at most 2^24 handles: none has this number.
        assert!(copied(&relay, 0x7FFF_FFFC).is_err());
    }

    /// A value whose start time is not its process's names no running
    /// relay, and neither does one whose process does not exist.
    #[test]
    fn a_relay_that_did_not_start_when_named_is_refused() {
        let own = this_process(0);
        assert!(relay(&own).is_ok());
        for started in [own.started + 1, own.started - 1] {
            let error = relay(&Named {
                started,
                ..this_process(0)
            })
            .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
            assert!(
                error.to_string().contains("does not name a running relay"),
                "{error}"
            );
        }
        // Process IDs are multiples of four: no process has this one.
        let nobody = Named {
            relay: u32::MAX,
            ..this_process(0)
        };
        assert!(relay(&nobody).is_err());
    }
}
