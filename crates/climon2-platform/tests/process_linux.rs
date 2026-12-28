//! The `process` seam on Linux: a process is identified through procfs, by
//! its boot ID and its start in clock ticks (#204). The fixture and its
//! helpers are `support/owned_process.rs`; what Linux and macOS share is
//! `process_unix.rs`.
#![cfg(target_os = "linux")]

#[path = "support/owned_process.rs"]
mod owned_process;

use climon2_platform::process::{self, unix};
use owned_process::{fixture, give_up, gone, reported, reporting_fixture};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::process::{CommandExt, ExitStatusExt},
    process::{Child, Command, Stdio},
    time::Duration,
};

/// The fixture of this suite: in mode `named` it first takes a name that
/// holds a space, parentheses, a newline and a byte that is no text. In
/// modes `threaded` and `threaded-exec` it ignores the hang-up and ends its
/// main thread, so that only this one runs it on; `threaded-exec` then
/// execs `sleep` once a line reaches its terminal.
#[test]
#[ignore = "owned subprocess fixture"]
fn owned_process_fixture() {
    owned_process::run(|mode| {
        if mode == "named" {
            std::fs::write("/proc/self/comm", b"a ) name\n\xff(").unwrap();
        }
        if mode.starts_with("threaded") {
            // SAFETY: only sets how a signal is handled.
            unsafe { libc::signal(libc::SIGHUP, libc::SIG_IGN) };
            end_main_thread();
        }
        if mode == "threaded-exec" {
            println!("fixture-ready");
            std::io::stdout().flush().unwrap();
            std::io::stdin().read_line(&mut String::new()).unwrap();
            panic!("{}", Command::new("sleep").arg("600").exec());
        }
    });
}

/// Ends the main thread of this process, and it alone, from another thread.
/// It is a zombie in procfs from then on, though the process runs.
fn end_main_thread() {
    extern "C" fn end_this_thread(_: libc::c_int) {
        // SAFETY: ends the calling thread and runs nothing else.
        unsafe { libc::syscall(libc::SYS_exit, 0) };
    }
    let handler = end_this_thread as extern "C" fn(libc::c_int);
    // SAFETY: the handler makes one system call, which is all it may do in a
    // signal; the signal goes to this process's main thread, whose ID is the
    // process's.
    unsafe {
        libc::signal(libc::SIGUSR1, handler as libc::sighandler_t);
        let main = libc::getpid();
        assert_ne!(libc::gettid(), main, "a test runs beside the main thread");
        assert_eq!(
            libc::syscall(libc::SYS_tgkill, main, main, libc::SIGUSR1),
            0
        );
    }
    give_up::wait_for("the main thread's end", || {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
        stat.contains(") Z ").then_some(())
    });
}

/// #204: now since the Unix epoch, read from the clock the identity is derived from:
/// /proc/stat's boot epoch plus CLOCK_BOOTTIME. That epoch is truncated to a whole second
/// and the wall clock can step away from it, so wall-clock bounds can miss a correct identity.
fn boot_clock_since_epoch() -> Duration {
    let stat = std::fs::read_to_string("/proc/stat").unwrap();
    let boot_epoch = stat
        .lines()
        .find_map(|line| line.strip_prefix("btime "))
        .unwrap()
        .parse()
        .unwrap();
    let mut since_boot = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut since_boot) },
        0
    );
    Duration::from_secs(boot_epoch)
        + Duration::new(
            u64::try_from(since_boot.tv_sec).unwrap(),
            u32::try_from(since_boot.tv_nsec).unwrap(),
        )
}

/// #133 / ADR 0005: a Linux daemon records its machine as systemd's machine ID,
/// which survives reboots, and its PID namespace as the inode that
/// `/proc/self/ns/pid` names. A machine ID that does not survive a reboot,
/// as on a host whose ID is mounted from `/run`, is not recorded (ADR 0014,
/// #441).
#[test]
fn linux_origin_is_the_machine_id_and_the_pid_namespace() {
    let link = std::fs::read_link("/proc/self/ns/pid").unwrap();
    let inode: u64 = link
        .to_str()
        .and_then(|link| link.strip_prefix("pid:["))
        .and_then(|link| link.strip_suffix(']'))
        .unwrap()
        .parse()
        .unwrap();
    let machine = std::fs::read_to_string("/etc/machine-id")
        .ok()
        .map(|id| id.trim().to_owned())
        .filter(|id| id.len() == 32 && id.chars().all(|digit| digit.is_ascii_hexdigit()))
        .filter(|_| machine_id_survives_reboots());
    let origin = climon2_platform::origin::current().unwrap();
    assert_eq!(origin.pid_namespace, Some(inode));
    assert_eq!(origin.machine_id.map(String::from), machine);
}

/// Whether this host's `/etc/machine-id` survives a reboot, read from this
/// process's mounts apart from the code under test: the last mount at the
/// file, at `/etc` or at the root is neither a tmpfs nor an overlay.
fn machine_id_survives_reboots() -> bool {
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap();
    let holder = mounts.lines().rfind(|line| {
        let point = line.split(' ').nth(4);
        ["/etc/machine-id", "/etc", "/"].map(Some).contains(&point)
    });
    let kind = holder
        .and_then(|line| line.split_once(" - "))
        .and_then(|(_, tail)| tail.split(' ').next());
    !matches!(kind, Some("tmpfs" | "overlay"))
}

#[test]
fn linux_daemon_identity_does_not_depend_on_the_wall_clock_epoch() {
    use climon2_core::metadata::SessionMetadata;
    let (mut child, _master) = fixture("sleep");
    let identity = process::linux_identity(child.id()).unwrap().unwrap();
    let bytes = include_bytes!("../../climon2-core/tests/goldens/metadata-v1.json");
    let mut metadata = SessionMetadata::from_json(
        std::path::Path::new("550e8400-e29b-41d4-a716-446655440000.pty"),
        bytes,
    )
    .unwrap();
    metadata.daemon_pid = child.id();
    metadata.daemon_start_time = 0;
    metadata.daemon_linux_identity = Some(identity);
    assert!(process::is_same_daemon(&metadata).unwrap());
    metadata.daemon_linux_identity.as_mut().unwrap().start_ticks += 1;
    assert!(!process::is_same_daemon(&metadata).unwrap());
    metadata.daemon_linux_identity.as_mut().unwrap().start_ticks -= 1;
    metadata.daemon_linux_identity.as_mut().unwrap().boot_id =
        "00000000-0000-0000-0000-000000000000".parse().unwrap();
    assert!(!process::is_same_daemon(&metadata).unwrap());
    metadata.daemon_linux_identity = None;
    assert!(process::is_same_daemon(&metadata).is_err());
    child.kill().unwrap();
    child.wait().unwrap();
}

#[cfg(target_arch = "x86_64")]
mod procfs_reaping {
    use super::*;

    struct Probe(Child);

    impl Drop for Probe {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    #[ignore = "owned subprocess fixture"]
    fn identity_reader() {
        let pid = std::env::var("CLIMON2_REAPED_PID")
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(unsafe { libc::ptrace(libc::PTRACE_TRACEME, 0, 0, 0) }, 0);
        println!("trace-tid={}", unsafe { libc::syscall(libc::SYS_gettid) });
        std::io::stdout().flush().unwrap();
        unsafe { libc::raise(libc::SIGTRAP) };
        assert!(process::start_time(pid).unwrap().is_none());
    }

    fn wait_tracee(tid: i32) -> i32 {
        let mut status = 0;
        assert_eq!(
            unsafe { libc::waitpid(tid, &mut status, libc::__WALL) },
            tid
        );
        status
    }

    fn reap_after_stat_open(tid: i32, probe: u32, target: &mut Child) {
        let expected = std::path::PathBuf::from(format!("/proc/{}/stat", target.id()));
        let mut entry = true;
        // A probe that never opens the target's stat ends: it is then no
        // longer stopped, which fails the check below.
        loop {
            assert_eq!(unsafe { libc::ptrace(libc::PTRACE_SYSCALL, tid, 0, 0) }, 0);
            assert!(libc::WIFSTOPPED(wait_tracee(tid)));
            if !entry {
                let mut registers: libc::user_regs_struct = unsafe { std::mem::zeroed() };
                assert_eq!(
                    unsafe { libc::ptrace(libc::PTRACE_GETREGS, tid, 0, &mut registers) },
                    0
                );
                if matches!(
                    registers.orig_rax as libc::c_long,
                    libc::SYS_open | libc::SYS_openat
                ) && (registers.rax as i64) >= 0
                {
                    let fd = format!("/proc/{probe}/fd/{}", registers.rax);
                    if std::fs::read_link(fd).unwrap() == expected {
                        assert!(target.wait().unwrap().success());
                        return;
                    }
                }
            }
            entry = !entry;
        }
    }

    #[test]
    fn process_reaped_between_procfs_open_and_read_is_absent() {
        let mut target = Command::new("/usr/bin/true").spawn().unwrap();
        assert!(gone(target.id()));
        let mut probe = Probe(
            Command::new(std::env::current_exe().unwrap())
                .args(fixture::fixture_args("procfs_reaping::identity_reader"))
                .env("CLIMON2_REAPED_PID", target.id().to_string())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut reader = BufReader::new(probe.0.stdout.take().unwrap());
        let tid: i32 = loop {
            let mut line = String::new();
            assert_ne!(reader.read_line(&mut line).unwrap(), 0);
            if let Some(tid) = line.trim().strip_prefix("trace-tid=") {
                break tid.parse().unwrap();
            }
        };
        assert!(libc::WIFSTOPPED(wait_tracee(tid)));
        assert_eq!(
            unsafe {
                libc::ptrace(
                    libc::PTRACE_SETOPTIONS,
                    tid,
                    0,
                    libc::PTRACE_O_EXITKILL | libc::PTRACE_O_TRACESYSGOOD,
                )
            },
            0
        );
        // Stop the real identity read after open, then reap before its read syscall.
        reap_after_stat_open(tid, probe.0.id(), &mut target);
        assert_eq!(unsafe { libc::ptrace(libc::PTRACE_CONT, tid, 0, 0) }, 0);
        assert!(libc::WIFEXITED(wait_tracee(tid)));
        assert!(probe.0.wait().unwrap().success());
    }
}

#[test]
fn linux_identity_handles_arbitrary_name_bytes_and_uses_epoch_microseconds() {
    let before = boot_clock_since_epoch();
    let (mut child, _master) = fixture("named");
    let identity = process::start_time(child.id());
    child.kill().unwrap();
    child.wait().unwrap();
    let identity = identity.unwrap().unwrap();
    let after = boot_clock_since_epoch();
    let started = Duration::from_micros(identity);
    // Both sides share /proc's whole-second boot epoch, so its rounding cancels; the start
    // time still truncates to a clock tick, well inside this second.
    assert!(started >= before - Duration::from_secs(1));
    assert!(started <= after);
}

/// #645: a job whose parent exited was reparented away from the leader, so it is not the
/// leader's descendant, but it is still on the session's terminal: observing records its
/// group, and the kill reaches it after the leader died and the terminal detached.
#[test]
fn issue645_kill_session_reaches_an_orphaned_job_that_is_not_the_leaders_descendant() {
    let (mut child, _master, lines, terminal) = reporting_fixture("orphan");
    let job = reported(&lines, "job=");
    let mut session = unix::TerminalSession::new(child.id(), terminal).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    let orphaned = parent_of(job) != child.id();
    let own_job = unsafe { libc::getpgid(job as i32) } == job as i32;
    session.kill().unwrap();
    let job_gone = gone(job);
    unsafe {
        libc::kill(job as i32, libc::SIGKILL);
    }
    assert!(orphaned, "the job must not be the leader's child");
    assert!(own_job, "the job must lead its own process group");
    assert!(job_gone, "an orphaned job of the session survived");
}

fn parent_of(pid: u32) -> u32 {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    status
        .lines()
        .find_map(|line| line.strip_prefix("PPid:"))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

/// Whether `child`, killed or not by the test, had been: the signal that
/// ended it by now. One still running is killed here, so that none is left.
fn ended_by(child: &mut Child) -> Option<i32> {
    let ended = child.try_wait().unwrap();
    let _ = child.kill();
    let _ = child.wait();
    ended.and_then(|status| status.signal())
}

/// #1876: a leader whose main thread ended while another runs it on is a
/// zombie in procfs but no ended process: it is still identified, and the
/// kill reaches it. Left alive, it kept whoever then waited to reap it.
#[test]
fn issue1876_kill_session_reaches_a_leader_whose_main_thread_ended() {
    let (mut child, _master, _, terminal) = reporting_fixture("threaded");
    let runs = process::start_time(child.id()).unwrap().is_some();
    let mut session = unix::TerminalSession::new(child.id(), terminal).unwrap();
    session.kill().unwrap();
    assert_eq!(ended_by(&mut child), Some(libc::SIGKILL));
    assert!(runs, "a process one thread still runs was taken for ended");
}

/// #1876: a leader looked at while a thread other than its main one execs is
/// a zombie in procfs for that moment. Its group is recorded all the same, so
/// once the hang-up has detached the terminal, which then lists it no more,
/// the kill still reaches the command it became, which ignores the hang-up.
#[test]
fn issue1876_a_leader_looked_at_while_a_thread_execs_is_killed_after_the_hang_up() {
    let (mut child, mut master, _, terminal) = reporting_fixture("threaded-exec");
    let mut session = unix::TerminalSession::new(child.id(), terminal).unwrap();
    master.write_all(b"\n").unwrap();
    let comm = format!("/proc/{}/comm", child.id());
    // While the exec gives the thread the process's ID, procfs may find no
    // process there: the open or the read fails. The child is not reaped yet,
    // so neither means that it is gone.
    let name = || match std::fs::read_to_string(&comm) {
        Err(error) if matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ESRCH)) => {
            String::new()
        }
        name => name.unwrap(),
    };
    give_up::wait_for("the exec", || (name() == "sleep\n").then_some(()));
    drop(master);
    session.kill().unwrap();
    assert_eq!(ended_by(&mut child), Some(libc::SIGKILL));
}
