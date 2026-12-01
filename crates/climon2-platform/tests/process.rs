#![cfg(any(target_os = "macos", target_os = "linux"))]

use climon2_platform::process;
use std::os::unix::process::ExitStatusExt;
use std::{
    fs::File,
    io::{BufRead, BufReader, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

fn fixture(mode: &str) -> (Child, File) {
    let (child, master, _, _) = reporting_fixture(mode);
    (child, master)
}

/// #204: now since the Unix epoch, read from the clock the identity is derived from:
/// /proc/stat's boot epoch plus CLOCK_BOOTTIME. That epoch is truncated to a whole second
/// and the wall clock can step away from it, so wall-clock bounds can miss a correct identity.
#[cfg(target_os = "linux")]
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

/// The terminal device `fd` refers to, as the daemon captures its PTY slave.
fn terminal_of(fd: i32) -> process::Terminal {
    let mut name = [0 as libc::c_char; 128];
    assert_eq!(
        unsafe { libc::ttyname_r(fd, name.as_mut_ptr(), name.len()) },
        0
    );
    let name = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) };
    process::Terminal::from_path(std::path::Path::new(name.to_str().unwrap())).unwrap()
}

/// Also returns the fixture's PTY slave device and every line it printed before
/// `fixture-ready`. The fixture leads a new session controlled by that PTY.
fn reporting_fixture(mode: &str) -> (Child, File, String, process::Terminal) {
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
    command.args([
        "--ignored",
        "--exact",
        "owned_process_fixture",
        "--nocapture",
    ]);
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
enum Membership {
    LeaderGroup,
    Job,
    NewSession,
}

/// A HUP-ignoring child of the fixture: in the fixture's own process group, in its own
/// process group (a job), or in its own session.
fn spawn_member(membership: Membership) -> Child {
    spawn_child("ignore", membership).0
}

/// A child fixture in `mode`, and every line it printed up to `fixture-ready`.
fn spawn_child(mode: &str, membership: Membership) -> (Child, String) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--ignored",
            "--exact",
            "owned_process_fixture",
            "--nocapture",
        ])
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
    let mut child = command.spawn().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("fixture-ready") {
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
    }
    (child, line)
}

fn reported(lines: &str, key: &str) -> u32 {
    lines
        .split_whitespace()
        .find_map(|field| field.strip_prefix(key))
        .unwrap()
        .parse()
        .unwrap()
}

fn gone(pid: u32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while process::start_time(pid).unwrap().is_some() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

#[test]
#[ignore = "owned subprocess fixture"]
fn owned_process_fixture() {
    let mode = std::env::var("CLIMON2_PLATFORM_FIXTURE").unwrap();
    #[cfg(target_os = "linux")]
    if mode == "named" {
        std::fs::write("/proc/self/comm", b"a ) name\n\xff(").unwrap();
    }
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
        process::TerminalSession::new(std::process::id(), terminal_of(0))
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
        _ => loop {
            std::thread::sleep(Duration::from_secs(60));
        },
    }
}

/// #133 / ADR 0005: a Linux daemon records its machine as systemd's machine ID,
/// which survives reboots, and its PID namespace as the inode that
/// `/proc/self/ns/pid` names.
#[test]
#[cfg(target_os = "linux")]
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
        .filter(|id| !id.is_empty());
    let origin = climon2_platform::origin::current().unwrap();
    assert_eq!(origin.pid_namespace, Some(inode));
    assert_eq!(origin.machine_id.map(String::from), machine);
}

/// #133 / ADR 0005: a macOS daemon records its machine as the hardware UUID
/// that `ioreg` shows as `IOPlatformUUID`, and no PID namespace.
#[test]
#[cfg(target_os = "macos")]
fn macos_origin_is_the_hardware_uuid() {
    let output = Command::new("ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let uuid = text
        .lines()
        .find_map(|line| line.trim().strip_prefix("\"IOPlatformUUID\" = \""))
        .unwrap()
        .trim_end_matches('"')
        .replace('-', "")
        .to_lowercase();
    let origin = climon2_platform::origin::current().unwrap();
    assert_eq!(origin.machine_id.map(String::from), Some(uuid));
    assert_eq!(origin.pid_namespace, None);
}

#[test]
#[cfg(target_os = "linux")]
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
        "00000000-0000-0000-0000-000000000000".into();
    assert!(!process::is_same_daemon(&metadata).unwrap());
    metadata.daemon_linux_identity = None;
    assert!(process::is_same_daemon(&metadata).is_err());
    child.kill().unwrap();
    child.wait().unwrap();
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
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
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut entry = true;
        loop {
            assert!(Instant::now() < deadline, "probe never opened target stat");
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
                .args([
                    "--ignored",
                    "--exact",
                    "procfs_reaping::identity_reader",
                    "--nocapture",
                ])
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
#[cfg(target_os = "linux")]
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

#[test]
fn issue19_waitpid_preserves_exit_and_real_signal_status() {
    let (mut child, _master) = fixture("exit");
    assert_eq!(process::wait(child.id()).unwrap().code().unwrap(), 37);
    let _ = child.wait();
    let (mut child, _master) = fixture("signal");
    assert_eq!(process::wait(child.id()).unwrap().code().unwrap(), 143);
    let _ = child.wait();
}

#[test]
fn issue19_waitpid_refuses_non_child_instead_of_fabricating_exit_status() {
    let error = process::wait(std::process::id()).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(libc::ECHILD));
}

#[test]
fn issue19_hangup_escalates_group_after_real_five_seconds() {
    let (mut child, master, _, terminal) = reporting_fixture("ignore");
    let started = Instant::now();
    let mut session = process::TerminalSession::new(child.id(), terminal).unwrap();
    let status = process::hangup(&mut session, || drop(master)).unwrap();
    let _ = child.wait();
    assert_eq!(status.code().unwrap(), 137);
    assert!(started.elapsed() >= Duration::from_secs(5));
    assert!(started.elapsed() < Duration::from_secs(8));
}

/// #19: `signal_group` signals the whole group, tolerates a nonexistent one and refuses
/// out-of-range IDs. (0 and 1 are refused too, but are never passed here: under a mutated
/// guard they would signal the test's own group or every process.)
#[test]
fn issue19_signal_group_signals_the_group_and_tolerates_a_nonexistent_one() {
    let (mut child, _master) = fixture("sleep");
    process::signal_group(child.id(), process::Signal::Terminate).unwrap();
    assert_eq!(process::wait(child.id()).unwrap().code().unwrap(), 143);
    let _ = child.wait();
    // Above macOS's PID range, so no real group can be hit.
    process::signal_group(i32::MAX as u32, process::Signal::Kill).unwrap();
    assert!(process::signal_group(u32::MAX, process::Signal::Kill).is_err());
}

/// #19/#27: the leave policy's kill reaches every job-control process group of the session,
/// even after the leader died (which detaches the terminal), provided the group was observed
/// while the leader lived; never a process that started its own session.
#[test]
fn issue19_kill_session_kills_every_job_but_not_new_sessions() {
    let (mut child, _master, lines, terminal) = reporting_fixture("session");
    let (job, outsider) = (reported(&lines, "job="), reported(&lines, "outsider="));
    assert_ne!(unsafe { libc::getpgid(job as i32) }, child.id() as i32);
    let mut session = process::TerminalSession::new(child.id(), terminal).unwrap();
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
    assert!(process::TerminalSession::new(0, terminal).is_err());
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
    let session = |leader: u32, terminal| process::TerminalSession::new(leader, terminal).unwrap();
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
    process::TerminalSession::new(child.id(), terminal)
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
    let mut session = process::TerminalSession::new(child.id(), terminal).unwrap();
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

/// #645: a job whose parent exited was reparented away from the leader, so it is not the
/// leader's descendant, but it is still on the session's terminal: observing records its
/// group, and the kill reaches it after the leader died and the terminal detached.
#[test]
#[cfg(target_os = "linux")]
fn issue645_kill_session_reaches_an_orphaned_job_that_is_not_the_leaders_descendant() {
    let (mut child, _master, lines, terminal) = reporting_fixture("orphan");
    let job = reported(&lines, "job=");
    let mut session = process::TerminalSession::new(child.id(), terminal).unwrap();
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

#[cfg(target_os = "linux")]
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

/// #19: only a character device can name the terminal that scopes a session kill.
#[test]
fn issue19_terminal_must_be_a_character_device() {
    let file = tempfile::NamedTempFile::new_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    assert!(process::Terminal::from_path(file.path()).is_err());
    assert!(
        process::Terminal::from_path(std::path::Path::new("/nonexistent-climon2-tty")).is_err()
    );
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
    assert!(process::validate_cwd(std::path::Path::new("/nonexistent-climon2-cwd")).is_err());
    let cwd = std::env::current_dir().unwrap();
    process::validate_cwd(&cwd).unwrap();
}

/// #15: a cwd that is a file, or a directory the user cannot search, is rejected up front.
#[test]
fn issue15_file_and_unsearchable_cwd_are_rejected() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("file");
    std::fs::write(&file, b"").unwrap();
    let error = process::validate_cwd(&file).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotADirectory);
    let locked = directory.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).unwrap();
    let error = process::validate_cwd(&locked).unwrap_err();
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
        .args([
            "--exact",
            "issue312_an_immediate_exit_ends_with_its_code_and_flushes_nothing",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(125));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("lost"));
}
