//! Probe 1: the web monitor's two loopback listeners, 127.0.0.1 and ::1 on
//! one port, and what another socket can then bind. `bind-pair` stands for
//! the web monitor, `bind` for any other program, and `connect` shows which
//! of them a dial reaches.

use crate::util::{emit, Args};
use serde_json::{json, Value};
use socket2::{Domain, Protocol, Socket, Type};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Sets `SO_EXCLUSIVEADDRUSE`. Returns 0, or the Winsock error.
#[cfg(windows)]
fn set_exclusive(s: &Socket) -> i32 {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::{
        setsockopt, WSAGetLastError, SOCKET, SOL_SOCKET, SO_EXCLUSIVEADDRUSE,
    };
    let one: i32 = 1;
    let rc = unsafe {
        setsockopt(
            s.as_raw_socket() as SOCKET,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            &one as *const i32 as *const u8,
            4,
        )
    };
    if rc == 0 {
        0
    } else {
        unsafe { WSAGetLastError() }
    }
}

/// Only Windows has the option; elsewhere the request is reported as -1.
#[cfg(not(windows))]
fn set_exclusive(_: &Socket) -> i32 {
    -1
}

struct Opts {
    excl: bool,
    reuse: bool,
    dual: bool,
    listen: bool,
}

impl Opts {
    fn new(a: &Args) -> Self {
        Opts {
            excl: a.flag("excl"),
            reuse: a.flag("reuse"),
            dual: a.flag("dual"),
            listen: a.flag("listen"),
        }
    }
}

fn os_error<T>(r: std::io::Result<T>) -> Option<i32> {
    r.err().map(|e| e.raw_os_error().unwrap_or(-1))
}

/// Makes a socket for `sa`, sets the options asked for, binds and, when
/// asked, listens. Returns what happened, and the socket when every step
/// worked. `--dual` clears `IPV6_V6ONLY`, so that `::` also takes IPv4.
fn open(sa: SocketAddr, o: &Opts, tag: &str) -> (Value, Option<Socket>) {
    let domain = if sa.is_ipv4() {
        Domain::IPV4
    } else {
        Domain::IPV6
    };
    let s = Socket::new(domain, Type::STREAM, Some(Protocol::TCP)).expect("socket");
    let excl_err = o.excl.then(|| set_exclusive(&s));
    let reuse_err = o.reuse.then(|| os_error(s.set_reuse_address(true)));
    let dual_err = (o.dual && sa.is_ipv6()).then(|| os_error(s.set_only_v6(false)));
    let v6only = sa.is_ipv6().then(|| s.only_v6().ok());
    let bind_err = os_error(s.bind(&sa.into()));
    let listen_err = if bind_err.is_none() && o.listen {
        os_error(s.listen(16))
    } else {
        None
    };
    let ok = bind_err.is_none() && listen_err.is_none();
    let report = json!({
        "probe": "bind", "tag": tag, "addr": sa.to_string(),
        "excl": o.excl, "reuse": o.reuse, "dual": o.dual, "v6only": v6only,
        "setsockopt_excl_err": excl_err, "setsockopt_reuse_err": reuse_err,
        "setsockopt_dual_err": dual_err,
        "bind_err": bind_err, "listen": o.listen, "listen_err": listen_err, "ok": ok,
    });
    (report, ok.then_some(s))
}

fn port(a: &Args) -> u16 {
    a.n("port", 47400) as u16
}

/// Any other program: one socket on `--addr`, held for `--hold` ms.
pub fn bind(a: &Args) {
    let tag = a.s("tag", "");
    let ip: IpAddr = a.s("addr", "127.0.0.1").parse().expect("--addr");
    let o = Opts::new(a);
    let (report, socket) = open(SocketAddr::new(ip, port(a)), &o, &tag);
    emit(report);
    if let (Some(s), true) = (socket, o.listen) {
        serve(vec![TcpListener::from(s)], &tag, a.n("hold", 0));
    }
}

/// The web monitor: 127.0.0.1 and ::1 on one port. It starts only when both
/// bind and listen; otherwise it holds neither.
pub fn bind_pair(a: &Args) {
    let tag = a.s("tag", "web");
    let o = Opts {
        listen: true,
        ..Opts::new(a)
    };
    let mut listeners = Vec::new();
    for ip in ["127.0.0.1", "::1"] {
        let (report, socket) = open(SocketAddr::new(ip.parse().unwrap(), port(a)), &o, &tag);
        emit(report);
        listeners.extend(socket.map(TcpListener::from));
    }
    let started = listeners.len() == 2;
    emit(
        json!({"probe": "bind-pair", "tag": tag, "port": port(a), "excl": o.excl, "started": started}),
    );
    if started {
        serve(listeners, &tag, a.n("hold", 0));
    }
}

/// Accepts connections until `hold_ms` passes, answering each with this
/// process's pid, its tag and the address that accepted, so the dialler
/// learns who took it.
fn serve(listeners: Vec<TcpListener>, tag: &str, hold_ms: u64) {
    for l in &listeners {
        l.set_nonblocking(true).unwrap();
    }
    let end = Instant::now() + Duration::from_millis(hold_ms);
    while Instant::now() < end {
        let mut idle = true;
        for l in &listeners {
            match l.accept() {
                Ok((mut c, peer)) => {
                    idle = false;
                    c.set_nonblocking(false).ok();
                    let local = l.local_addr().map(|x| x.to_string()).unwrap_or_default();
                    let reply =
                        json!({"acceptor_pid": std::process::id(), "tag": tag, "local": local});
                    let _ = c.write_all(format!("{reply}\n").as_bytes());
                    emit(
                        json!({"probe": "accepted", "tag": tag, "local": local, "peer": peer.to_string()}),
                    );
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => {
                    emit(json!({"probe": "accept_err", "tag": tag, "err": e.raw_os_error()}));
                }
            }
        }
        if idle {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Dials `--addr`, or each address `--host` resolves to in the order the
/// resolver gives them, and reports who answered the first that connects.
pub fn connect(a: &Args) {
    let targets: Vec<SocketAddr> = match a.get("host") {
        Some(host) => (host.as_str(), port(a))
            .to_socket_addrs()
            .map(Iterator::collect)
            .unwrap_or_default(),
        None => vec![SocketAddr::new(
            a.s("addr", "127.0.0.1").parse().expect("--addr"),
            port(a),
        )],
    };
    let timeout = Duration::from_millis(a.n("timeout", 3000));
    let mut tried = Vec::new();
    let mut reply = String::new();
    let mut reached = None;
    for sa in &targets {
        let t0 = Instant::now();
        let r = TcpStream::connect_timeout(sa, timeout);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        match r {
            Ok(mut c) => {
                c.set_read_timeout(Some(Duration::from_millis(2000))).ok();
                let _ = c.read_to_string(&mut reply);
                tried.push(json!({"addr": sa.to_string(), "connect_err": null, "ms": ms}));
                reached = Some(sa.to_string());
                break;
            }
            Err(e) => tried
                .push(json!({"addr": sa.to_string(), "connect_err": e.raw_os_error(), "ms": ms})),
        }
    }
    emit(json!({
        "probe": "connect", "tag": a.s("tag", ""), "host": a.get("host"),
        "resolved": targets.iter().map(|sa| sa.to_string()).collect::<Vec<_>>(),
        "tried": tried, "reached": reached, "reply": reply.trim(),
    }));
}
