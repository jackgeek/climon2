//! Probes 1 and 2: listening sockets, SO_EXCLUSIVEADDRUSE, SO_REUSEADDR, and
//! a listener handed to a child through a one-entry handle list.

use crate::util::{emit, last_error, pid, spawn_with_one_handle, Args};
use serde_json::json;
use socket2::{Domain, Protocol, Socket, Type};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::windows::io::{AsRawSocket, FromRawSocket, IntoRawSocket};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Networking::WinSock::{
    getsockopt, setsockopt, WSAStartup, SOCKET, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, SO_REUSEADDR,
    WSADATA,
};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};

fn set_opt(s: &Socket, opt: i32) -> i32 {
    let one: i32 = 1;
    let rc = unsafe {
        setsockopt(
            s.as_raw_socket() as SOCKET,
            SOL_SOCKET,
            opt,
            &one as *const i32 as *const u8,
            4,
        )
    };
    if rc == 0 {
        0
    } else {
        unsafe { windows_sys::Win32::Networking::WinSock::WSAGetLastError() }
    }
}

fn get_opt(raw: SOCKET, opt: i32) -> i32 {
    let mut v: i32 = -1;
    let mut len: i32 = 4;
    unsafe { getsockopt(raw, SOL_SOCKET, opt, &mut v as *mut i32 as *mut u8, &mut len) };
    v
}

fn addr(a: &Args) -> SocketAddr {
    format!("{}:{}", a.s("addr", "127.0.0.1"), a.n("port", 47100))
        .parse()
        .unwrap()
}

/// Binds (and optionally listens) with the named options, reports the
/// result, then serves connections for `--hold` milliseconds.
pub fn bind(a: &Args) {
    let tag = a.s("tag", "");
    let sa = addr(a);
    let s = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).unwrap();
    let excl_rc = if a.flag("excl") { Some(set_opt(&s, SO_EXCLUSIVEADDRUSE)) } else { None };
    let reuse_rc = if a.flag("reuse") { Some(set_opt(&s, SO_REUSEADDR)) } else { None };
    let bind_rc = s.bind(&sa.into()).err().and_then(|e| e.raw_os_error());
    let listen_rc = if bind_rc.is_none() && a.flag("listen") {
        s.listen(16).err().and_then(|e| e.raw_os_error())
    } else {
        None
    };
    emit(json!({
        "probe": "bind", "tag": tag, "addr": sa.to_string(),
        "excl": a.flag("excl"), "reuse": a.flag("reuse"),
        "setsockopt_excl_err": excl_rc, "setsockopt_reuse_err": reuse_rc,
        "bind_err": bind_rc, "listen": a.flag("listen"), "listen_err": listen_rc,
        "ok": bind_rc.is_none() && listen_rc.is_none(),
    }));
    let hold = a.n("hold", 0);
    if hold > 0 && bind_rc.is_none() && a.flag("listen") {
        serve(TcpListener::from(s), &tag, hold);
    }
}

/// Accepts connections until `hold_ms` passes, answering each with this
/// process's pid and tag so the dialler learns who accepted it.
fn serve(l: TcpListener, tag: &str, hold_ms: u64) {
    l.set_nonblocking(true).unwrap();
    let end = Instant::now() + Duration::from_millis(hold_ms);
    while Instant::now() < end {
        match l.accept() {
            Ok((mut c, peer)) => {
                c.set_nonblocking(false).ok();
                let _ = c.write_all(format!("{{\"acceptor_pid\":{},\"tag\":\"{tag}\"}}\n", pid()).as_bytes());
                emit(json!({"probe": "accepted", "tag": tag, "peer": peer.to_string()}));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(e) => {
                emit(json!({"probe": "accept_err", "tag": tag, "err": e.raw_os_error()}));
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// Dials and reports who answered.
pub fn connect(a: &Args) {
    let sa = addr(a);
    let t0 = Instant::now();
    let r = TcpStream::connect_timeout(&sa, Duration::from_millis(a.n("timeout", 3000)));
    let (err, reply) = match r {
        Ok(mut c) => {
            c.set_read_timeout(Some(Duration::from_millis(2000))).ok();
            let mut buf = String::new();
            let _ = c.read_to_string(&mut buf);
            (None, buf.trim().to_string())
        }
        Err(e) => (e.raw_os_error(), String::new()),
    };
    emit(json!({
        "probe": "connect", "tag": a.s("tag", ""), "addr": sa.to_string(),
        "connect_err": err, "reply": reply, "ms": t0.elapsed().as_secs_f64() * 1000.0,
    }));
}

/// The upgrade restart: bind with SO_EXCLUSIVEADDRUSE, listen, start a child
/// holding only that socket, close this copy, then either wait for the child
/// (`--wait`) or exit at once.
pub fn handoff(a: &Args) {
    let sa = addr(a);
    let s = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).unwrap();
    let excl = set_opt(&s, SO_EXCLUSIVEADDRUSE);
    s.bind(&sa.into()).expect("bind");
    s.listen(16).expect("listen");
    let raw = s.into_raw_socket();
    let hold = a.n("hold", 20000);
    let (proc_, child) = spawn_with_one_handle(
        raw as HANDLE,
        &["sock-child".into(), "--handle".into(), raw.to_string(), "--hold".into(), hold.to_string(), "--tag".into(), "child".into()],
    );
    let close_rc = unsafe { windows_sys::Win32::Networking::WinSock::closesocket(raw as SOCKET) };
    emit(json!({
        "probe": "sock-handoff", "addr": sa.to_string(), "setsockopt_excl_err": excl,
        "socket": raw, "child_pid": child, "parent_closesocket_rc": close_rc,
        "parent_waits": a.flag("wait"),
    }));
    if a.flag("wait") {
        unsafe {
            let w = WaitForSingleObject(proc_, INFINITE);
            let mut code = 0u32;
            GetExitCodeProcess(proc_, &mut code);
            emit(json!({"probe": "sock-handoff-waited", "wait": w == WAIT_OBJECT_0, "child_exit": code}));
        }
    }
    unsafe { CloseHandle(proc_) };
}

pub fn child(a: &Args) {
    let mut wsa: WSADATA = unsafe { std::mem::zeroed() };
    unsafe { WSAStartup(0x0202, &mut wsa) };
    let raw: u64 = a.get("handle").unwrap().parse().unwrap();
    let excl = get_opt(raw as SOCKET, SO_EXCLUSIVEADDRUSE);
    let reuse = get_opt(raw as SOCKET, SO_REUSEADDR);
    let l = unsafe { TcpListener::from_raw_socket(raw) };
    let local = l.local_addr().map(|x| x.to_string()).map_err(|e| e.raw_os_error());
    emit(json!({
        "probe": "sock-child", "socket": raw, "local_addr": format!("{local:?}"),
        "SO_EXCLUSIVEADDRUSE": excl, "SO_REUSEADDR": reuse, "gle": last_error(),
    }));
    serve(l, &a.s("tag", "child"), a.n("hold", 20000));
    emit(json!({"probe": "sock-child-exit"}));
}
