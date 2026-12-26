//! #1433 (spec #1300, ADR 0025): what the packaged web monitor promises on
//! Windows alone, at the Web layer: `c2 web` in a test home, real programs,
//! no browser. The scenarios are the Windows form of WREQ-01, WREQ-01-W,
//! and the ways a console stops the web monitor (WLIFE-02-W, the part with
//! no web view). Every other scenario is written once for every platform,
//! in `web.rs`, `web_requests.rs` and `web_page.rs`.
#![cfg(windows)]

#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    Terminal, as_account,
    browser::{Request, Visitor},
    give_up, second_account,
    web::{self, Signal, WebMonitor},
};
use socket2::{Domain, Socket, Type};
use std::{
    fs, io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    os::windows::io::AsRawSocket,
};
use support::{
    Package,
    web::{c2, config, started},
};
use windows_sys::Win32::Networking::WinSock::{
    SO_EXCLUSIVEADDRUSE, SO_REUSEADDR, SOCKET, SOL_SOCKET, setsockopt,
};

climon2_test_term::console_interrupter!();

/// What a socket may ask for before it binds.
const OPTIONS: [Option<i32>; 3] = [None, Some(SO_REUSEADDR), Some(SO_EXCLUSIVEADDRUSE)];

/// A new socket bound to `address`, with `option` set on it first.
fn bound(address: SocketAddr, option: Option<i32>) -> io::Result<Socket> {
    let socket = Socket::new(Domain::for_address(address), Type::STREAM, None)?;
    if let Some(option) = option {
        let on: i32 = 1;
        // The option value is a live i32 of the stated size.
        let status = unsafe {
            setsockopt(
                socket.as_raw_socket() as SOCKET,
                SOL_SOCKET,
                option,
                (&raw const on).cast(),
                size_of::<i32>() as i32,
            )
        };
        assert_eq!(status, 0, "{}", io::Error::last_os_error());
    }
    socket.bind(&address.into())?;
    Ok(socket)
}

/// Each bind of each of `addresses` with each of [`OPTIONS`] that did not
/// fail as one of an address that is taken.
fn binds(addresses: &[SocketAddr]) -> Vec<String> {
    let mut wrong = Vec::new();
    for address in addresses {
        for option in OPTIONS {
            let said = match bound(*address, option) {
                Ok(_) => "was bound".to_owned(),
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                    ) =>
                {
                    continue;
                }
                Err(error) => error.to_string(),
            };
            wrong.push(format!("{address} with {option:?}: {said}"));
        }
    }
    wrong
}

/// Holds that a request to each address of `web` is answered by it: with
/// its own page's build, `build`.
fn assert_answers(web: &WebMonitor, build: &str) {
    for address in web.addresses() {
        assert_eq!(stated_build(address), build, "{address}");
    }
}

/// The build that the page at `address` states.
fn stated_build(address: SocketAddr) -> String {
    let asked = Request::new("GET", "/").host(&format!("localhost:{}", address.port()));
    let page = Visitor::at(address).ask(&asked);
    assert_eq!(page.status, "200 OK", "{address}");
    let build = climon2_test_term::browser_pairing::stated_build(page.text());
    build.expect("the page states its build").to_owned()
}

/// WREQ-01-W: while `c2 web` runs, no other program binds either of its two
/// addresses at its port, whatever it asks for, as the same account and as
/// a second one, and what connects to `localhost` still reaches the web
/// monitor. That stays so while another program has the port on every
/// other address of the machine, which Windows may allow it.
#[test]
fn wreq_01_w_no_other_program_takes_an_address_of_c2_web() {
    let package = Package::new();
    let web = started(&package, "");
    let addresses = web.addresses();
    assert_eq!(web.listeners(), addresses);
    let build = stated_build(addresses[0]);

    assert_eq!(binds(&addresses), [""; 0], "as the same account");
    assert_answers(&web, &build);

    let every = [
        IpAddr::from(Ipv4Addr::UNSPECIFIED),
        IpAddr::from(Ipv6Addr::UNSPECIFIED),
    ];
    for option in OPTIONS {
        let beside: Vec<Socket> = every
            .iter()
            .filter_map(|every| bound(SocketAddr::new(*every, web.port()), option).ok())
            .collect();
        for socket in &beside {
            socket.listen(8).expect("listen beside the web monitor");
        }
        assert_answers(&web, &build);
    }

    if let Some((account, password)) = second_account() {
        let wrong = as_account(&account, &password, || binds(&addresses));
        assert_eq!(wrong, [""; 0], "as a second account");
        assert_answers(&web, &build);
    }
    assert_eq!(web.listeners(), addresses);
    web.stopped();
    // With the web monitor gone, its addresses are free again.
    for address in addresses {
        bound(address, Some(SO_EXCLUSIVEADDRUSE)).expect("the address is free");
    }
    package.isolation.assert_clean();
}

/// Holds that a web monitor of `package` which served on `port` left
/// nothing: no state file, and nothing that listens.
fn assert_gone(package: &Package, port: u16) {
    let state = web::state_file(&package.isolation.climon2_home());
    assert!(!state.exists(), "{}", state.display());
    for address in web::loopback_addresses(port) {
        assert!(TcpStream::connect(address).is_err(), "{address}");
    }
}

/// WLIFE-02-W, with no web view: Ctrl+C and Ctrl+Break in the console of
/// `c2 web` each stop it with 130, which the launcher passes on, and the
/// home then starts another.
#[test]
fn wlife_02_w_ctrl_c_and_ctrl_break_stop_c2_web_with_130() {
    let package = Package::new();
    for signal in [Signal::CtrlC, Signal::CtrlBreak] {
        let web = started(&package, "");
        let port = web.port();
        let stopped = web.stop(signal);
        assert_eq!(stopped.status.code(), Some(130), "{signal:?}: {stopped:?}");
        let printed = web::lines(&stopped.stdout);
        let last = printed.last().map(String::as_str);
        assert_eq!(last, Some("c2 web: stopped: Ctrl+C"), "{signal:?}");
        assert_gone(&package, port);
    }
    package.isolation.assert_clean();
}

/// Every log of a web monitor in the package's home, one after the other.
fn logs(package: &Package) -> String {
    let folder = package.isolation.climon2_home().join(r"logs\general");
    let logs = fs::read_dir(folder).into_iter().flatten().flatten();
    let logs = logs.filter(|log| log.file_name().to_string_lossy().starts_with("web-"));
    logs.map(|log| fs::read_to_string(log.path()).unwrap_or_default())
        .collect()
}

/// `c2 web` serving in a console of its own, and its port. The port was free
/// a moment before, so any program can take it first: another is then tried.
fn in_a_console(package: &Package) -> (Terminal, u16) {
    let file = package.isolation.climon2_home().join("config.toml");
    for _ in 0..10 {
        let (port, held) = web::taken_port();
        drop(held);
        fs::write(&file, config(port, "")).unwrap();
        let command = c2(package, &["web"]);
        let mut terminal = package.isolation.terminal(command, 30, 120);
        let serves = support::found(&mut terminal, |screen| {
            let taken = screen.contains("cannot listen on");
            (taken || screen.contains("Press Ctrl+C to stop.")).then_some(!taken)
        });
        if serves.expect("c2 web serves or says why not") {
            return (terminal, port);
        }
    }
    panic!("another program took the port that was free, ten times over");
}

/// WLIFE-02-W, with no web view: closing the console that `c2 web` runs in
/// stops it with 129, its state file and its port are gone, and the home
/// starts another. The status is read from the log, since the terminal that
/// would show it is gone. A sign-out and a shutdown reach the web monitor
/// as this does and cannot be made in a test: `climon2-platform` holds that
/// they give the same signal.
#[test]
fn wlife_02_w_closing_the_console_stops_c2_web_with_129() {
    let package = Package::new();
    let (mut terminal, port) = in_a_console(&package);
    terminal.close();
    give_up::wait_for("the web monitor to stop with 129", || {
        logs(&package)
            .contains("web monitor stopped status=129 ")
            .then_some(())
    });
    package.isolation.assert_clean();
    assert_gone(&package, port);
    drop(terminal);
    started(&package, "").stopped();
    package.isolation.assert_clean();
}
