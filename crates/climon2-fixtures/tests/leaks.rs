use climon2_test_term::{Isolation, Terminal, bin_path, give_up};
use nix::{
    errno::Errno,
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use std::{
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
};

/// Kills the deliberate leaks even when an assertion fails, so a red run leaves nothing behind.
struct Leaks(Vec<Pid>);

impl Drop for Leaks {
    fn drop(&mut self) {
        for &pid in &self.0 {
            let _ = kill(pid, Signal::SIGKILL);
        }
    }
}

/// A file no one creates: a leak waits for it, so it lives until the test kills it,
/// however long a loaded machine takes to get there (#1729). The fixture's own give-up
/// ends a leak whose test was killed.
fn never(isolation: &Isolation) -> PathBuf {
    isolation.home().join("never")
}

fn pid_from(path: &Path) -> Pid {
    give_up::wait_for(&format!("{}", path.display()), || {
        let pid = fs::read_to_string(path).ok()?;
        Some(Pid::from_raw(pid.parse().unwrap()))
    })
}

fn wait_gone(pid: Pid) {
    give_up::wait_for(&format!("process {pid} to exit"), || {
        (kill(pid, None) == Err(Errno::ESRCH)).then_some(())
    });
}

fn assert_leak_found_then_clean(isolation: &Isolation, leaks: &Leaks) {
    let found = catch_unwind(AssertUnwindSafe(|| isolation.assert_clean()));
    assert!(found.is_err(), "leak check missed {:?}", leaks.0);
    for &pid in &leaks.0 {
        kill(pid, Signal::SIGKILL).unwrap();
        wait_gone(pid);
    }
    isolation.assert_clean();
}

/// #21.5: an orphan that cleared its environment in the test's session is still a leak.
#[test]
fn leak_check_finds_an_environment_cleared_orphan_in_the_session() {
    let isolation = Isolation::new();
    let pid_file = isolation.home().join("orphan.pid");
    let mut command = isolation.command("/bin/sh");
    command.args([
        "-c",
        "set -m; trap '' HUP; env -i \"$0\" write-pid \"$1\" await-file \"$2\" \
         </dev/null >/dev/null 2>&1 &",
    ]);
    command.arg(bin_path("climon2-fixture"));
    command.arg(&pid_file);
    command.arg(never(&isolation));
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    assert_eq!(give_up::exit_code(&mut terminal), 0);
    drop(terminal);
    let leaks = Leaks(vec![pid_from(&pid_file)]);
    assert_leak_found_then_clean(&isolation, &leaks);
}

/// #21.5: like a session daemon and its command, environment-cleared processes in new
/// sessions whose parents have exited are still leaks.
#[test]
fn leak_check_finds_environment_cleared_processes_in_detached_sessions() {
    let isolation = Isolation::new();
    let daemon = isolation.home().join("daemon.pid");
    let command_pid = isolation.home().join("command.pid");
    let mut command = isolation.command(bin_path("climon2-fixture"));
    command.args(["sleep", "100", "detach", "10", "write-pid"]);
    command.arg(&daemon);
    command.args(["detach", "4", "write-pid"]);
    command.arg(&command_pid);
    command.arg("await-file");
    command.arg(never(&isolation));
    command.args(["sleep", "300", "exit", "0"]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    assert_eq!(give_up::exit_code(&mut terminal), 0);
    drop(terminal);
    let daemon = pid_from(&daemon);
    let leaks = Leaks(vec![pid_from(&command_pid)]);
    wait_gone(daemon);
    assert_leak_found_then_clean(&isolation, &leaks);
}

/// #21.5: a daemon that forks into a new session several times, each parent exiting as soon
/// as its child leads its session, leaves a leak even when no process-table sample saw any
/// of the short-lived parents.
#[test]
fn leak_check_finds_a_multiply_detached_process_whose_parents_exited_unsampled() {
    const HOPS: usize = 4;
    let isolation = Isolation::new();
    let parents: Vec<_> = (0..HOPS)
        .map(|hop| isolation.home().join(format!("parent-{hop}.pid")))
        .collect();
    let leak = isolation.home().join("leak.pid");
    // Innermost first: the leak waits to be killed; each parent records itself, detaches the next
    // process, and exits as soon as that process leads its own session.
    let mut script: Vec<std::ffi::OsString> = vec!["write-pid".into(), leak.clone().into()];
    script.extend(["await-file".into(), never(&isolation).into()]);
    for parent in parents.iter().rev() {
        let mut outer: Vec<std::ffi::OsString> = vec!["write-pid".into(), parent.into()];
        outer.extend(["detach".into(), script.len().to_string().into()]);
        outer.append(&mut script);
        script = outer;
    }
    let mut command = isolation.command(bin_path("climon2-fixture"));
    command.arg("detach");
    command.arg(script.len().to_string());
    command.args(&script);
    command.args(["exit", "0"]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    assert_eq!(give_up::exit_code(&mut terminal), 0);
    drop(terminal);
    let parents: Vec<_> = parents.iter().map(|path| pid_from(path)).collect();
    let leaks = Leaks(vec![pid_from(&leak)]);
    for &parent in &parents {
        wait_gone(parent);
    }
    assert_leak_found_then_clean(&isolation, &leaks);
}
