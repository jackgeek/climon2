//! A terminal that is not a session's own, opened by a program started from
//! that session (#681), through the installed product on macOS and Linux: an
//! editor started in a session hands the session's variables to every
//! terminal it opens, for as long as it runs.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::Terminal;
use support::{Package, TIMEOUT, detach, kill_session, scripted, type_until, wait_file};

/// Saves the session's variables, then answers each line typed.
const SESSION: &str = r#"env | grep '^CLIMON2_SESSION_' > "$HOME/names.tmp"
mv "$HOME/names.tmp" "$HOME/names"
echo SESSION-READY
while IFS= read -r line; do echo "READ-$line"; done"#;

/// Starts a relay in a session of its own, after saying how deep that is.
const RELAY: &str = r#"echo "depth:$CLIMON2_SESSION_DEPTH"
c2 relay -l 127.0.0.1:0
echo "RELAY-STATUS=$?""#;

/// A session, and the variables its command passes on to what it starts.
struct Session {
    package: Package,
    id: String,
    names: String,
}

impl Session {
    fn start() -> Self {
        let package = Package::new();
        let args = ["exec", "--detached", "/bin/bash", "-c", SESSION];
        let output = scripted(&package, "c2", &args);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        let id = String::from_utf8(output.stdout).unwrap().trim().to_owned();
        let names = wait_file(&package.isolation.home().join("names"));
        assert!(names.contains(&id), "{names}");
        Self { package, id, names }
    }

    /// `c2 <args>` in a new terminal that inherited the session's variables.
    fn elsewhere(&self, args: &[&str]) -> Terminal {
        let mut command = self.package.command("c2");
        command.args(args);
        for (name, value) in self.names.lines().filter_map(|line| line.split_once('=')) {
            command.env(name, value);
        }
        Terminal::spawn(command, 30, 120).unwrap()
    }

    fn end(self) {
        kill_session(&self.package, &self.id);
        self.package.assert_clean();
    }
}

#[test]
fn a_monitor_outside_the_session_it_inherited_shows_it() {
    let session = Session::start();
    let mut monitor = session.elsewhere(&["monitor"]);
    monitor.wait_for_text("SESSION-READY", TIMEOUT).unwrap();
    monitor.send("\x1dx").unwrap();
    assert_eq!(monitor.wait_exit(TIMEOUT).unwrap(), 0);
    session.end();
}

#[test]
fn attach_outside_the_session_it_inherited_attaches_to_it() {
    let session = Session::start();
    let mut client = session.elsewhere(&["attach", &session.id]);
    type_until(&mut client, "ping\n", "READ-ping");
    detach(&mut client, &session.id);
    session.end();
}

/// `exec` starts a session at depth 1 without a warning. The relay still
/// refuses to start in it: it goes by every session its environment came
/// through, because a terminal program inside a session draws its terminals
/// on that session's screen.
#[test]
fn a_session_started_outside_the_one_it_inherited_is_not_nested_but_runs_no_relay() {
    let session = Session::start();
    let mut started = session.elsewhere(&["exec", "/bin/bash", "-c", RELAY]);
    started.wait_for_text("depth:1", TIMEOUT).unwrap();
    assert_eq!(started.wait_exit(TIMEOUT).unwrap(), 0);
    let received = String::from_utf8_lossy(&started.received()).into_owned();
    assert!(!received.contains("nested for the"), "{received}");
    for text in ["RELAY-STATUS=125", "cannot start in a nested session"] {
        assert!(received.contains(text), "{text}: {received}");
    }
    let links = session.package.isolation.climon2_home().join("links");
    assert!(!links.exists(), "the relay touched the home");
    session.end();
}
