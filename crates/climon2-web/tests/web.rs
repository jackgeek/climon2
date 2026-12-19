//! #1325 (spec #1300): the web monitor's executable, run as a program in a
//! test home with no terminal. The scenarios of the acceptance documents
//! run it through `c2 web` in a package (`climon2-e2e`, `tests/web.rs`);
//! these tests hold the executable's own promises: its arguments, its exit
//! statuses and what it prints.
#![cfg(unix)]

use climon2_test_term::{
    Isolation,
    web::{self, Answer, WebMonitor},
};
use nix::sys::signal::Signal;
use std::{fs, net::TcpListener, process::Output};

const WEB: &str = env!("CARGO_BIN_EXE_climon2-web");

fn port_only(port: u16) -> String {
    format!("[web]\nport = {port}\n")
}

/// A web monitor in `home`, on a free port.
fn started(home: &Isolation) -> WebMonitor {
    WebMonitor::start_on_free_port(home, &home.command(WEB), port_only)
        .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"))
}

/// The output of a start that was refused.
fn refused(home: &Isolation, args: &[&str]) -> Output {
    let mut command = home.command(WEB);
    command.args(args);
    match WebMonitor::start(home, &command) {
        Ok(_) => panic!("the web monitor started"),
        Err(refused) => refused,
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// Started, it says where it listens, answers on each loopback address
/// and on no other, with the page's document or the refusal, and stops on Ctrl+C, a termination or a hang-up with
/// 128 + the signal, leaving no state file.
#[test]
fn it_serves_on_loopback_until_a_signal_stops_it() {
    for (signal, status) in [
        (Signal::SIGINT, 130),
        (Signal::SIGTERM, 143),
        (Signal::SIGHUP, 129),
    ] {
        let home = Isolation::new();
        let web = started(&home);
        let addresses = web.addresses();
        assert_eq!(web.listeners(), addresses, "{signal}");
        for address in &addresses {
            for (path, status) in [("/", "HTTP/1.1 200 OK"), ("/x", "HTTP/1.1 404 Not Found")] {
                let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n");
                let answer = web::ask(*address, request.as_bytes());
                let answer = Answer::parse(&answer).expect("an HTTP answer");
                assert_eq!(answer.status, status, "{address}{path}");
            }
        }
        let state_file = web.state_file().to_owned();
        let listed: Vec<_> = addresses.iter().map(ToString::to_string).collect();
        let stopped = web.stop(signal);
        assert_eq!(stopped.status.code(), Some(status), "{signal}");
        assert_eq!(
            text(&stopped.stdout),
            format!(
                "c2 web: listening on {}. Press Ctrl+C to stop.\n",
                listed.join(" and ")
            ),
            "{signal}"
        );
        assert_eq!(text(&stopped.stderr), "", "{signal}");
        assert!(!state_file.exists(), "{signal}");
        home.assert_clean();
    }
}

/// An argument is a usage error: status 2 and the usage of `c2 web`,
/// before the climon2 home is touched.
#[test]
fn an_argument_is_a_usage_error_that_touches_no_home() {
    let home = Isolation::new();
    for args in [&["--port", "1"][..], &["status"], &["--force"]] {
        let refused = refused(&home, args);
        assert_eq!(refused.status.code(), Some(2), "{args:?}");
        assert_eq!(text(&refused.stdout), "", "{args:?}");
        let said = text(&refused.stderr);
        assert!(said.starts_with("climon2: error: "), "{said}");
        assert!(
            said.ends_with("\nusage: c2 web [-f]\nRun 'c2 web --help' for more.\n"),
            "{said}"
        );
    }
    let left: Vec<_> = fs::read_dir(home.climon2_home()).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
}

/// A start that is refused fails with the climon2 error code and one line
/// that says why: a mistake in `config.toml`, a port in use, or a web
/// monitor that already runs in the home.
#[test]
fn a_refused_start_fails_with_125_and_says_why() {
    let home = Isolation::new();
    let config = home.climon2_home().join("config.toml");
    fs::write(&config, "[web]\nport = 0\n").unwrap();
    let mistaken = refused(&home, &[]);
    assert_eq!(mistaken.status.code(), Some(125));
    assert_eq!(text(&mistaken.stdout), "");
    assert_eq!(
        text(&mistaken.stderr),
        "climon2: error: config.toml is invalid: web.port must be an integer from 1 to 65535\n"
    );

    let holder = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = holder.local_addr().unwrap().port();
    fs::write(&config, port_only(port)).unwrap();
    let taken = refused(&home, &[]);
    assert_eq!(taken.status.code(), Some(125));
    assert_eq!(
        text(&taken.stderr),
        format!(
            "climon2: error: cannot listen on 127.0.0.1:{port}: another program is using the \
             port, and c2 web uses no other (the web.port setting chooses it)\n"
        )
    );
    assert!(!web::state_file(&home.climon2_home()).exists());

    let first = started(&home);
    let second = refused(&home, &[]);
    assert_eq!(second.status.code(), Some(125));
    assert_eq!(text(&second.stdout), "");
    assert_eq!(
        text(&second.stderr),
        format!(
            "climon2: error: a web monitor is already running in this climon2 home (process \
             {}, port {})\n",
            first.pid(),
            first.port()
        )
    );
    first.stop(Signal::SIGTERM);
    home.assert_clean();
}
