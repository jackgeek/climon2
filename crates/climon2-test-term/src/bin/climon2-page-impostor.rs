//! Test-only: the impostor stand-in for the Page layer's harness, which is
//! not written in Rust (spec #1300, Testing Decisions). It answers at
//! loopback ports where nothing else listens: a web monitor's, while that
//! one is stopped, or a hostile site's own. It is never shipped.
//!
//! `climon2-page-impostor <port>...` listens on each port, on every
//! loopback address of the machine, and prints one line, `listening`,
//! once it does. It serves the pages of
//! `climon2_test_term::impostor` until its standard input ends, and then
//! ends, with its ports free again.

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    use climon2_test_term::{impostor::Impostor, web::loopback_addresses};
    use std::{
        io::{self, Read as _},
        process::ExitCode,
    };

    let ports: Result<Vec<u16>, _> = std::env::args().skip(1).map(|port| port.parse()).collect();
    let Some(ports) = ports.ok().filter(|ports| !ports.is_empty()) else {
        eprintln!("climon2-page-impostor: the ports to answer at, as its source says");
        return ExitCode::from(2);
    };
    let addresses: Vec<_> = ports.into_iter().flat_map(loopback_addresses).collect();
    let impostor = match Impostor::answer_at(&addresses) {
        Ok(impostor) => impostor,
        Err(error) => {
            eprintln!("climon2-page-impostor: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!("listening");
    let _ = io::stdin().lock().read_to_end(&mut Vec::new());
    drop(impostor.stop());
    ExitCode::SUCCESS
}

#[cfg(not(unix))]
fn main() {}
