//! Test-only: the transport stand-in for the Page layer's harness, which
//! is not written in Rust (spec #1300, Testing Decisions). It gives a web
//! monitor a public address over HTTPS on this machine. It is never
//! shipped.
//!
//! `climon2-page-transport <name> [<ending>]` opens a front for the host
//! name `name`, which states its public address in `X-Forwarded-Host` and
//! leaves the other address headers as they came. With `ending`, the
//! front changes one byte of each file whose path ends so, on its way to
//! the browser (`climon2_transport_stand_in::alter`). It prints two
//! lines: `address`, a space and the public address to list in
//! `web.addresses`, then `front`, a space and the loopback port the front
//! listens on. It then reads one line from its standard input, the port
//! of the web monitor to carry to, and prints `forwarding`. It carries
//! until its standard input ends, and then ends.
use climon2_transport_stand_in::{Headers, Transport};
use std::{
    io::{self, BufRead as _, Read as _},
    net::{Ipv4Addr, SocketAddr},
    process::ExitCode,
};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let transport = match arguments.as_slice() {
        [name] => Transport::open(name, Headers::UNCHANGED),
        [name, ending] => Transport::open_changing(name, Headers::UNCHANGED, ending),
        _ => {
            eprintln!("climon2-page-transport: a host name, and how a changed file's path ends");
            return ExitCode::from(2);
        }
    };
    println!("address {}", transport.address());
    println!("front {}", transport.front().port());
    let mut stdin = io::stdin().lock();
    let mut line = String::new();
    let port = stdin
        .read_line(&mut line)
        .ok()
        .and(line.trim().parse().ok());
    let Some(port) = port else {
        eprintln!("climon2-page-transport: no port of a web monitor came");
        return ExitCode::FAILURE;
    };
    transport.forward_to(SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
    println!("forwarding");
    let _ = stdin.read_to_end(&mut Vec::new());
    ExitCode::SUCCESS
}
