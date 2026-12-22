//! The processes the `process` suites start and own (`process_unix.rs`,
//! `process_linux.rs`): this test binary again, as a fixture that leads a
//! new session on a pseudoterminal of its own, alone or with members in its
//! group, in a job of their own, or in a session of their own.
//!
//! Each suite has a test named `owned_process_fixture` that calls [`run`];
//! the functions here start that test as the fixture.

#[path = "../../../climon2-test-term/src/fixture.rs"]
pub mod fixture;
#[allow(dead_code, reason = "only `wait_for` is used here")]
#[path = "../../../climon2-test-term/src/give_up.rs"]
pub mod give_up;

use climon2_platform::process::{self, unix};
use std::os::unix::process::ExitStatusExt;
use std::{
    fs::File,
    io::{BufRead, BufReader, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    process::{Child, Command, Stdio},
};

pub fn fixture(mode: &str) -> (Child, File) {
    let (child, master, _, _) = reporting_fixture(mode);
    (child, master)
}

/// The terminal device `fd` refers to, as the daemon captures its PTY slave.
pub fn terminal_of(fd: i32) -> unix::Terminal {
    let mut name = [0 as libc::c_char; 128];
    assert_eq!(
        unsafe { libc::ttyname_r(fd, name.as_mut_ptr(), name.len()) },
        0
    );
    let name = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) };
    unix::Terminal::from_path(std::path::Path::new(name.to_str().unwrap())).unwrap()
}

/// Also returns the fixture's PTY slave device and every line it printed before
/// `fixture-ready`. The fixture leads a new session controlled by that PTY.
pub fn reporting_fixture(mode: &str) -> (Child, File, String, unix::Terminal) {
    // `openpty` descriptors are inheritable until marked close-on-exec, so no test thread may
    // fork in that window: a fixture inheriting another test's master would hold it open,
    // delaying that test's hangup until the inheriting fixture dies.
    static FORKS: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let forks = FORKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (mut master, mut slave) = (-1, -1);
    let allocation = climon2_platform::pty::allocation().unwrap();
    assert_eq!(
        unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        },
        0
    );
    drop(allocation);
    let (master, slave) = unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) };
    let terminal = terminal_of(slave.as_raw_fd());
    for file in [&master, &slave] {
        assert_ne!(
            unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) },
            -1
        );
    }
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(fixture::fixture_args("owned_process_fixture"));
    command
        .env("CLIMON2_PLATFORM_FIXTURE", mode)
        .stdin(slave)
        .stdout(Stdio::piped());
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    unix::before_fork();
    let mut child = command.spawn().unwrap();
    drop(forks);
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("fixture-ready") {
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
    }
    (child, master, line, terminal)
}

#[derive(Clone, Copy)]
pub enum Membership {
    LeaderGroup,
    Job,
    NewSession,
}

/// A HUP-ignoring child of the fixture: in the fixture's own process group, in its own
/// process group (a job), or in its own session.
pub fn spawn_member(membership: Membership) -> Child {
    spawn_child("ignore", membership).0
}

/// A child fixture in `mode`, and every line it printed up to `fixture-ready`.
pub fn spawn_child(mode: &str, membership: Membership) -> (Child, String) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(fixture::fixture_args("owned_process_fixture"))
        .env("CLIMON2_PLATFORM_FIXTURE", mode)
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    unsafe {
        command.pre_exec(move || {
            let result = match membership {
                Membership::LeaderGroup => 0,
                Membership::Job => libc::setpgid(0, 0),
                Membership::NewSession => libc::setsid(),
            };
            if result == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    unix::before_fork();
    let mut child = command.spawn().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("fixture-ready") {
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
    }
    (child, line)
}

pub fn reported(lines: &str, key: &str) -> u32 {
    lines
        .split_whitespace()
        .find_map(|field| field.strip_prefix(key))
        .unwrap()
        .parse()
        .unwrap()
}

/// Waits until no process has `pid`, as a killed process that is not this
/// test's child goes only when its new parent reaps it. A process that
/// stays ends the test as hung, and is killed then so that it is not left
/// behind.
pub fn gone(pid: u32) -> bool {
    let _left = KilledIfLeft(pid);
    give_up::wait_for("the process to go", || {
        process::start_time(pid).unwrap().is_none().then_some(())
    });
    true
}

/// Kills the process when the test gives up on it.
struct KilledIfLeft(u32);

impl Drop for KilledIfLeft {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // A positive PID of a process this test started.
            unsafe { libc::kill(self.0 as i32, libc::SIGKILL) };
        }
    }
}

/// The body of each suite's `owned_process_fixture`, the role this test
/// binary plays as a child: what `CLIMON2_PLATFORM_FIXTURE` names. `prepare`
/// is given the mode first, for a step only one suite's fixture takes.
pub fn run(prepare: impl FnOnce(&str)) {
    let mode = std::env::var("CLIMON2_PLATFORM_FIXTURE").unwrap();
    prepare(&mode);
    if mode == "session" {
        let mut members = [
            spawn_member(Membership::Job),
            spawn_member(Membership::NewSession),
        ];
        println!("job={} outsider={}", members[0].id(), members[1].id());
        println!("fixture-ready");
        std::io::stdout().flush().unwrap();
        // The test kills this leader first; waiting only keeps the members owned until then.
        for member in &mut members {
            let _ = member.wait();
        }
        std::process::exit(0);
    }
    if mode == "group" {
        let mut member = spawn_member(Membership::LeaderGroup);
        println!("member={}", member.id());
        println!("fixture-ready");
        std::io::stdout().flush().unwrap();
        let _ = member.wait();
        std::process::exit(0);
    }
    if mode == "orphan" {
        // The job's parent exits, so the job is no longer the leader's descendant.
        let (mut parent, lines) = spawn_child("orphaning", Membership::LeaderGroup);
        parent.wait().unwrap();
        println!("job={}", reported(&lines, "job="));
    }
    if mode == "orphaning" {
        let job = spawn_member(Membership::Job);
        println!("job={}", job.id());
        println!("fixture-ready");
        std::io::stdout().flush().unwrap();
        std::process::exit(0);
    }
    if mode == "self-kill" {
        let mut job = spawn_member(Membership::Job);
        unix::TerminalSession::new(std::process::id(), terminal_of(0))
            .unwrap()
            .kill()
            .unwrap();
        let status = job.wait().unwrap();
        println!("caller-survived job-signal={:?}", status.signal());
    }
    if mode == "ignore" {
        unsafe {
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
        }
    }
    println!("fixture-ready");
    std::io::stdout().flush().unwrap();
    match mode.as_str() {
        "exit" => std::process::exit(37),
        "signal" => unsafe {
            libc::raise(libc::SIGTERM);
        },
        // Stays until a test ends it with a signal or a hang-up.
        _ => loop {
            std::thread::park();
        },
    }
}
