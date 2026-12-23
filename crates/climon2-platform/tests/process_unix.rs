//! The Unix half of the `process` seam, and its exception module
//! `process::unix`: exact wait status, signalling a group, the terminal
//! session's leave policy and the working-directory check, on Linux and
//! macOS alike. The fixture and its helpers are `support/owned_process.rs`;
//! what only Linux has is `process_linux.rs`.
#![cfg(unix)]

#[path = "support/owned_process.rs"]
mod owned_process;

use climon2_platform::process::{self, unix};
use owned_process::{fixture, gone, reported, reporting_fixture};
use std::os::unix::process::ExitStatusExt;
use std::{io::Write, process::Command, time::Duration};

/// The fixture of this suite.
#[test]
#[ignore = "owned subprocess fixture"]
fn owned_process_fixture() {
    owned_process::run(|_| {});
}

#[test]
fn issue26_identity_uses_start_time_and_refuses_zero_or_pid_reuse() {
    let (mut child, _master) = fixture("sleep");
    let pid = child.id();
    let started = process::start_time(pid).unwrap().unwrap();
    assert!(started > 1_000_000_000_000_000);
    assert!(process::is_same_process(pid, started).unwrap());
    assert!(!process::is_same_process(pid, started + 1).unwrap());
    assert!(process::start_time(0).is_err());
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(!process::is_same_process(pid, started).unwrap());
}

/// #1357: a stop is the signal no process can catch or ignore, and a PID
/// that names no single process is refused.
#[test]
fn issue1357_a_stop_kills_and_refuses_pid_zero() {
    let (mut child, _master) = fixture("ignore");
    let pid = child.id();
    let started = process::start_time(pid).unwrap().unwrap();
    let stopped = process::stop(pid, started);
    // A child that was not stopped is ended by its handle, so that a
    // stop that fails leaves no process behind and nothing waits on it.
    if stopped.as_ref().ok() != Some(&true) {
        child.kill().unwrap();
    }
    let status = child.wait().unwrap();
    assert!(stopped.unwrap());
    assert_eq!(status.signal(), Some(libc::SIGKILL));
    assert!(process::stop(0, started).is_err());
}

#[test]
fn issue19_waitpid_preserves_exit_and_real_signal_status() {
    let (mut child, _master) = fixture("exit");
    assert_eq!(unix::wait(child.id()).unwrap().code().unwrap(), 37);
    let _ = child.wait();
    let (mut child, _master) = fixture("signal");
    assert_eq!(unix::wait(child.id()).unwrap().code().unwrap(), 143);
    let _ = child.wait();
}

#[test]
fn issue19_waitpid_refuses_non_child_instead_of_fabricating_exit_status() {
    let error = unix::wait(std::process::id()).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(libc::ECHILD));
}

/// A group that ignores the hang-up is killed once the grace has passed:
/// the hang-up asks for five seconds, which the test lets pass at once.
#[test]
fn issue19_hangup_escalates_group_after_five_seconds() {
    let (mut child, master, _, terminal) = reporting_fixture("ignore");
    let mut session = unix::TerminalSession::new(child.id(), terminal).unwrap();
    let mut asked = Vec::new();
    let status = unix::hangup(&mut session, || drop(master), |grace| asked.push(grace)).unwrap();
    let _ = child.wait();
    assert_eq!(status.code().unwrap(), 137);
    assert_eq!(asked, [Duration::from_secs(5)]);
}

/// #19: `signal_group` signals the whole group, tolerates a nonexistent one and refuses
/// out-of-range IDs. (0 and 1 are refused too, but are never passed here: under a mutated
/// guard they would signal the test's own group or every process.)
#[test]
fn issue19_signal_group_signals_the_group_and_tolerates_a_nonexistent_one() {
    let (mut child, _master) = fixture("sleep");
    unix::signal_group(child.id(), unix::Signal::Terminate).unwrap();
    assert_eq!(unix::wait(child.id()).unwrap().code().unwrap(), 143);
    let _ = child.wait();
    // Above macOS's PID range, so no real group can be hit.
    unix::signal_group(i32::MAX as u32, unix::Signal::Kill).unwrap();
    assert!(unix::signal_group(u32::MAX, unix::Signal::Kill).is_err());
}

/// #19/#27: the leave policy's kill reaches every job-control process group of the session,
/// even after the leader died (which detaches the terminal), provided the group was observed
/// while the leader lived; never a process that started its own session.
#[test]
fn issue19_kill_session_kills_every_job_but_not_new_sessions() {
    let (mut child, _master, lines, terminal) = reporting_fixture("session");
    let (job, outsider) = (reported(&lines, "job="), reported(&lines, "outsider="));
    assert_ne!(unsafe { libc::getpgid(job as i32) }, child.id() as i32);
    let mut session = unix::TerminalSession::new(child.id(), terminal).unwrap();
    session.observe().unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    session.kill().unwrap();
    let job_gone = gone(job);
    let outsider_alive = process::start_time(outsider).unwrap().is_some();
    unsafe {
        libc::kill(job as i32, libc::SIGKILL);
        libc::kill(outsider as i32, libc::SIGKILL);
    }
    assert!(job_gone, "job in another process group survived");
    assert!(outsider_alive, "process in its own session was killed");
    assert!(unix::TerminalSession::new(0, terminal).is_err());
}

/// #19/#27: candidates come only from the given terminal, and must also be in the given
/// session. Another session on another PTY (same user) and a process that setsid'd away are
/// never signalled, whichever of the two constraints is mismatched.
#[test]
fn issue19_kill_session_only_signals_session_members_on_the_given_terminal() {
    let (mut first, _first_master, lines, first_terminal) = reporting_fixture("session");
    let (job, outsider) = (reported(&lines, "job="), reported(&lines, "outsider="));
    let (mut second, _second_master, _, second_terminal) = reporting_fixture("sleep");
    let alive = |pid: u32| process::start_time(pid).unwrap().is_some();
    let session = |leader: u32, terminal| unix::TerminalSession::new(leader, terminal).unwrap();
    session(second.id(), first_terminal).kill().unwrap();
    session(first.id(), second_terminal).kill().unwrap();
    let mismatched_survived = [first.id(), job, outsider, second.id()].map(alive);
    session(first.id(), first_terminal).kill().unwrap();
    let first_signal = first.wait().unwrap().signal();
    let job_gone = gone(job);
    let others_survived = [outsider, second.id()].map(alive);
    let _ = second.kill();
    let _ = second.wait();
    unsafe {
        libc::kill(job as i32, libc::SIGKILL);
        libc::kill(outsider as i32, libc::SIGKILL);
    }
    assert_eq!(
        mismatched_survived, [true; 4],
        "a mismatched kill signalled something"
    );
    assert_eq!(first_signal, Some(libc::SIGKILL));
    assert!(job_gone, "job of the session survived");
    assert_eq!(others_survived, [true; 2], "a non-member was signalled");
}

/// #19/#27: candidates come only from the kernel's terminal and recorded-group lists, never
/// from every process: a real session member that the detached terminal no longer lists, and
/// whose group was never observed, is not signalled even though `getsid` matches.
#[test]
fn issue19_kill_session_never_enumerates_beyond_terminal_and_observed_groups() {
    let (mut child, _master, lines, terminal) = reporting_fixture("session");
    let (job, outsider) = (reported(&lines, "job="), reported(&lines, "outsider="));
    child.kill().unwrap();
    child.wait().unwrap();
    let member = unsafe { libc::getsid(job as i32) } == child.id() as i32;
    unix::TerminalSession::new(child.id(), terminal)
        .unwrap()
        .kill()
        .unwrap();
    let job_alive = process::start_time(job).unwrap().is_some();
    unsafe {
        libc::kill(job as i32, libc::SIGKILL);
        libc::kill(outsider as i32, libc::SIGKILL);
    }
    assert!(member, "the job must still be a session member");
    assert!(job_alive, "an unlisted, unobserved member was signalled");
}

/// #19: a session captured while its leader is on the terminal (as the daemon does at spawn)
/// kills a member left in the leader's own group, even when the leader exits before any later
/// look (the detached terminal then no longer lists the member).
#[test]
fn issue19_kill_session_reaches_the_leaders_group_without_later_observation() {
    let (mut child, _master, lines, terminal) = reporting_fixture("group");
    let member = reported(&lines, "member=");
    let mut session = unix::TerminalSession::new(child.id(), terminal).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    let grouped = unsafe { libc::getpgid(member as i32) } == child.id() as i32;
    session.kill().unwrap();
    let member_gone = gone(member);
    unsafe {
        libc::kill(member as i32, libc::SIGKILL);
    }
    assert!(grouped, "the member must still be in the leader's group");
    assert!(member_gone, "a member of the leader's group survived");
}

/// #19: only a character device can name the terminal that scopes a session kill.
#[test]
fn issue19_terminal_must_be_a_character_device() {
    let file = tempfile::NamedTempFile::new().unwrap();
    assert!(unix::Terminal::from_path(file.path()).is_err());
    assert!(unix::Terminal::from_path(std::path::Path::new("/nonexistent-climon2-tty")).is_err());
}

/// #19: a session member ending its own session kills the other members but not itself.
#[test]
fn issue19_kill_session_spares_the_calling_process() {
    let (mut child, _master, lines, _) = reporting_fixture("self-kill");
    let _ = child.kill();
    let _ = child.wait();
    assert!(
        lines.contains("caller-survived job-signal=Some(9)"),
        "{lines}"
    );
}

#[test]
fn issue15_bad_cwd_is_rejected_before_pty_can_fall_back() {
    assert!(unix::validate_cwd(std::path::Path::new("/nonexistent-climon2-cwd")).is_err());
    let cwd = std::env::current_dir().unwrap();
    unix::validate_cwd(&cwd).unwrap();
}

/// #15: a cwd that is a file, or a directory the user cannot search, is rejected up front.
#[test]
fn issue15_file_and_unsearchable_cwd_are_rejected() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("file");
    std::fs::write(&file, b"").unwrap();
    let error = unix::validate_cwd(&file).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotADirectory);
    let locked = directory.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).unwrap();
    let error = unix::validate_cwd(&locked).unwrap_err();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(error.raw_os_error(), Some(libc::EACCES));
}

/// #312: the descriptor limit is the shell's `ulimit -n`, the soft limit.
#[test]
fn issue312_the_descriptor_limit_is_the_soft_limit() {
    let output = Command::new("/bin/sh")
        .args(["-c", "ulimit -n"])
        .output()
        .unwrap();
    let shell = String::from_utf8(output.stdout).unwrap();
    assert_eq!(process::descriptor_limit().to_string(), shell.trim());
}

/// #312: only running out of descriptors, in the process or the system, is
/// read as that.
#[test]
fn issue312_only_emfile_and_enfile_are_out_of_descriptors() {
    use std::io::Error;
    assert!(process::out_of_descriptors(&Error::from_raw_os_error(
        libc::EMFILE
    )));
    assert!(process::out_of_descriptors(&Error::from_raw_os_error(
        libc::ENFILE
    )));
    assert!(!process::out_of_descriptors(&Error::from_raw_os_error(
        libc::EBADF
    )));
    assert!(!process::out_of_descriptors(&Error::other("full")));
}

/// #312: an immediate exit carries its code and skips exit handlers, so a
/// buffered write is lost.
#[test]
fn issue312_an_immediate_exit_ends_with_its_code_and_flushes_nothing() {
    const CHILD: &str = "CLIMON2_IMMEDIATE_EXIT_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let mut stdout = std::io::BufWriter::new(std::io::stdout());
        write!(stdout, "lost").unwrap();
        process::exit_immediately(125);
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args(fixture::fixture_args(
            "issue312_an_immediate_exit_ends_with_its_code_and_flushes_nothing",
        ))
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(125));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("lost"));
}
