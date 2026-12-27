//! Test-only: the blanket checks of the web monitor acceptance criteria
//! (spec #1300, Testing Decisions) as a program, for the Page layer's
//! harness, which is not written in Rust, and a stand-in for the tests of
//! the checks themselves. It is never shipped.
//!
//! - `climon2-blanket search <home> <used> [<place> <file>]...` searches
//!   the climon2 home `<home>`, and each `<file>`, which is all of what
//!   `<place>` names, for everything the run used. `<used>` is a JSON
//!   array of `{"kind": ..., "value": ...}`, of the kinds `pairing_code`,
//!   `pin`, `key` (hexadecimal) and `session_text`.
//! - `climon2-blanket contacts <pid>` checks that the process `<pid>`
//!   contacted nothing outside the machine.
//! - `climon2-blanket pose <printed> <address>` poses as a web monitor of
//!   `$CLIMON2_HOME` that prints `<printed>` and listens at `<address>`,
//!   until it is signalled. The tests that need it run on Linux alone, and
//!   Windows has no such stand-in.
//!
//! A check that fails says why on stderr and ends with status 1. A mistake
//! in the arguments ends with status 2.

fn main() -> std::process::ExitCode {
    use std::{panic, process::ExitCode};
    // A failed check panics with what it found: that alone is printed.
    panic::set_hook(Box::new(|failure| {
        let said = failure.payload();
        let said = said
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| said.downcast_ref::<&str>().copied());
        eprintln!("{}", said.unwrap_or("the check failed"));
    }));
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let checked = panic::catch_unwind(|| match arguments.as_slice() {
        ["search", home, used, rest @ ..] if rest.len().is_multiple_of(2) => {
            checks::search(home, used, rest)
        }
        ["contacts", pid] => checks::contacts(pid),
        #[cfg(unix)]
        ["pose", printed, address] => pose::pose(printed, address),
        _ => false,
    });
    match checked {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("climon2-blanket: search, contacts or pose, as its source says");
            ExitCode::from(2)
        }
        Err(_) => ExitCode::FAILURE,
    }
}

mod checks {
    use climon2_test_term::{blanket, web};
    use std::{fs, path::Path};

    /// Each function here gives whether its arguments could be read, and
    /// panics with what a check found.
    pub fn search(home: &str, used: &str, rest: &[&str]) -> bool {
        let Some(used) = read_used(used) else {
            return false;
        };
        for (kind, value) in &used {
            match kind.as_str() {
                "pairing_code" => blanket::web::pairing_code(value),
                "pin" => blanket::pin(value),
                "key" => blanket::key(&unhex(value)),
                "session_text" => blanket::web::session_text(value),
                _ => return false,
            }
        }
        let home = Path::new(home);
        blanket::web::check(home);
        for held in rest.chunks(2) {
            let bytes = fs::read(held[1]).unwrap_or_else(|error| panic!("{}: {error}", held[1]));
            blanket::web::check_held(home, &bytes, held[0]);
        }
        true
    }

    /// The kind and the value of each thing the file `used` lists.
    fn read_used(used: &str) -> Option<Vec<(String, String)>> {
        let used: serde_json::Value = serde_json::from_str(&fs::read_to_string(used).ok()?).ok()?;
        let text = |value: &serde_json::Value| value.as_str().map(str::to_owned);
        used.as_array()?
            .iter()
            .map(|used| Some((text(&used["kind"])?, text(&used["value"])?)))
            .collect()
    }

    fn unhex(hex: &str) -> Vec<u8> {
        assert!(
            hex.len().is_multiple_of(2) && hex.is_ascii(),
            "a key in hexadecimal"
        );
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hexadecimal digits"))
            .collect()
    }

    pub fn contacts(pid: &str) -> bool {
        let Ok(pid) = pid.parse::<u32>() else {
            return false;
        };
        if let Some(beyond) = web::reaches_beyond(pid, || ended(pid)) {
            panic!("the web monitor {beyond}");
        }
        true
    }

    #[cfg(unix)]
    fn ended(pid: u32) -> bool {
        use nix::{sys::signal, unistd::Pid};
        i32::try_from(pid).is_ok_and(|pid| signal::kill(Pid::from_raw(pid), None).is_err())
    }

    /// The system's tables name each socket's process, so nothing is asked
    /// again of a process that ended: it holds none.
    #[cfg(windows)]
    fn ended(_: u32) -> bool {
        false
    }
}

#[cfg(unix)]
mod pose {
    use climon2_test_term::web;
    use std::{
        fs,
        io::Write as _,
        net::TcpListener,
        os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _},
        path::Path,
        thread,
    };

    pub fn pose(printed: &str, address: &str) -> bool {
        let Ok(listener) = TcpListener::bind(address) else {
            return false;
        };
        let home = std::env::var_os("CLIMON2_HOME").expect("CLIMON2_HOME");
        let file = web::state_file(Path::new(&home));
        // As a web monitor keeps them: its user's alone, which the harness
        // checks of everything in the folder.
        let folder = file.parent().expect("the web folder");
        let mut private = fs::DirBuilder::new();
        private.recursive(true).mode(0o700);
        private.create(folder).expect("the web folder");
        let state = serde_json::json!({
            "addresses": [],
            "pid": std::process::id(),
            "port": listener.local_addr().expect("its address").port(),
            "since": 0,
            "socket": "",
            "started": 0,
            "version": "",
        });
        println!("{printed}");
        let mut written = fs::OpenOptions::new();
        written.write(true).create(true).truncate(true).mode(0o600);
        let mut written = written.open(file).expect("the state file");
        written
            .write_all(state.to_string().as_bytes())
            .expect("the state file");
        drop(written);
        loop {
            thread::park();
        }
    }
}
