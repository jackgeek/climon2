//! Moments a scenario marks for the release-timing suite (#1820).
//!
//! A release archive has no test hooks, so no test clock drives it, and a
//! bound the spec states in real time, such as "the monitor exits 2 to
//! 5 seconds after its exit starts", can only be checked against it on the
//! real clock. Tests read no real clock (`AGENTS.md`), so a scenario marks
//! the moments a bound runs between and reads no time at all: `cargo
//! xtask release-timing` runs it against an archive on quiet hardware,
//! stamps each mark on its own clock as it arrives and checks the bound
//! (`xtask/src/release_timing/bounds.rs`). In every other run a mark does
//! nothing.
//!
//! A mark is one line, its name, on a new connection to the address
//! [`VARIABLE`] names; the suite answers with one byte once it has stamped
//! it. So when [`mark`] returns, the stamp lies between its call and its
//! return.
//!
//! A scenario that must let real time pass, as one that holds that
//! something does not happen for a while, [`hold`]s: the suite answers
//! that mark only once the time its table gives has passed. In every other
//! run a hold, too, returns at once.
//!
//! A program a scenario runs marks too, as the library host does around
//! the library's calls, when the scenario passes [`VARIABLE`] on to it.
use std::{
    io::{Read, Write},
    net::TcpStream,
};

/// The variable naming the suite's address while it runs a scenario.
pub const VARIABLE: &str = "CLIMON2_RELEASE_TIMING";

/// Marks the moment `name` for the release-timing suite, when it runs
/// this scenario; otherwise does nothing. The same name may be marked
/// again: a bound names which of its marks it counts from.
pub fn mark(name: &str) {
    if let Some(address) = std::env::var_os(VARIABLE) {
        mark_at(&address.to_string_lossy(), name);
    }
}

/// Marks the moment `name` as [`mark`] does, and returns only once the
/// suite has let the time its table holds `name` for pass; returns at
/// once when the suite is not running this scenario.
pub fn hold(name: &str) {
    mark(name);
}

/// Whether the release-timing suite runs this scenario. A scenario that,
/// against an archive, counts what happens over a [`hold`] counts only
/// then: in every other run the hold returns at once.
pub fn active() -> bool {
    std::env::var_os(VARIABLE).is_some()
}

/// Marks `name` at the suite listening on `address`, and waits for its
/// answer.
fn mark_at(address: &str, name: &str) {
    let mut suite = TcpStream::connect(address)
        .unwrap_or_else(|error| panic!("the release-timing suite at {address}: {error}"));
    suite.set_nodelay(true).expect("send each mark at once");
    suite
        .write_all(format!("{name}\n").as_bytes())
        .expect("send the mark");
    let mut stamped = [0];
    suite
        .read_exact(&mut stamped)
        .unwrap_or_else(|error| panic!("the suite stamped no mark {name:?}: {error}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::BufRead, net::TcpListener, thread};

    /// A suite that takes `count` marks and gives their names.
    fn suite(count: usize) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let taken = thread::spawn(move || {
            let mut names = Vec::new();
            for stream in listener.incoming().take(count) {
                let mut stream = stream.unwrap();
                let mut name = String::new();
                std::io::BufReader::new(&stream)
                    .read_line(&mut name)
                    .unwrap();
                names.push(name);
                stream.write_all(b"+").unwrap();
            }
            names
        });
        (address, taken)
    }

    /// Each mark is its name on a line, on a connection of its own, and
    /// returns only once the suite has answered it.
    #[test]
    fn each_mark_is_its_name_on_a_line_the_suite_answers() {
        let (address, taken) = suite(2);
        mark_at(&address, "exit asked");
        mark_at(&address, "exited");
        assert_eq!(taken.join().unwrap(), ["exit asked\n", "exited\n"]);
    }

    /// A suite that closes without answering fails the scenario: its mark
    /// was not stamped.
    #[test]
    #[should_panic(expected = "the suite stamped no mark")]
    fn a_mark_the_suite_never_stamps_fails() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let closing = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut name = String::new();
            std::io::BufReader::new(&stream)
                .read_line(&mut name)
                .unwrap();
        });
        mark_at(&address, "lost");
        closing.join().unwrap();
    }

    /// Without the suite's variable a mark or a hold does nothing: no ordinary run
    /// connects anywhere.
    #[test]
    fn without_the_suite_a_mark_does_nothing() {
        assert!(std::env::var_os(VARIABLE).is_none());
        assert!(!active());
        mark("nothing listens");
        hold("nothing holds");
    }
}
