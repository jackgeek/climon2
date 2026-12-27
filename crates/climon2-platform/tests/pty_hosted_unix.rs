//! The session's command on a Unix terminal pair (#1659): started through the
//! exec helper, which is this test binary in the helper's role, as the
//! daemon runs itself; its output and input, its size, its end, a hang-up
//! and what a command that cannot start reports. Its own binary, so no other
//! test forks while a terminal's master is still open in this process.
#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;
#[allow(dead_code, reason = "only `wait_for` and `until` are used here")]
#[path = "../../climon2-test-term/src/give_up.rs"]
mod give_up;

use climon2_core::{
    enclosing::{SessionTerminal, TERMINAL_VARIABLE},
    exit::ExitStatus,
};
use climon2_platform::{
    process,
    pty::{self, Clock, Hosted, Start, StartFailure, Startup},
    runtime::{self, SocketStream},
    waiting::{Interest, Watch},
};
use std::{
    ffi::{OsStr, OsString},
    io,
    num::NonZeroU32,
    path::Path,
    process::{Command, Stdio},
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

/// The test that is the exec helper's role.
const HELPER_TEST: &str = "the_exec_helper";

/// The exec helper's role, when the daemon's arguments follow: it connects
/// to the startup socket and execs the command, or exits with why it could
/// not. Run as an ordinary test it does nothing.
#[test]
fn the_exec_helper() {
    let arguments: Vec<OsString> = std::env::args_os()
        .skip_while(|argument| argument != "--exec-command")
        .collect();
    if arguments.is_empty() {
        return;
    }
    let status = pty::helper(&arguments).expect("the exec helper's arguments");
    std::process::exit(i32::from(status));
}

/// A clock that stands still: the start waits for the helper however long
/// it takes, and a hung test ends at the harness's limit.
struct Still;

impl Clock for Still {
    fn now(&self) -> Instant {
        climon2_platform::clock::epoch()
    }

    fn look_again(&self, _period: Duration) {
        std::thread::yield_now();
    }
}

/// `argv` started in `cwd` as the daemon starts its command, on a 24 by 80
/// terminal. One start at a time: each forks.
fn started(argv: &[&str], cwd: &Path) -> Result<Hosted, StartFailure> {
    static STARTS: Mutex<()> = Mutex::new(());
    let _start = STARTS.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = tempfile::tempdir().unwrap();
    let arguments: Vec<OsString> = argv[1..].iter().map(OsString::from).collect();
    let mut helper = Command::new(std::env::current_exe().unwrap());
    helper.args(fixture::fixture_args(HELPER_TEST)).arg("--");
    let start = Start {
        command: OsStr::new(argv[0]),
        arguments: &arguments,
        cwd,
        rows: 24,
        cols: 80,
        helper,
    };
    let deadline = Still.now() + Duration::from_secs(1);
    let startup = Startup::bind(&folder.path().join("s.sock"), "id", deadline)?;
    Hosted::start(start, startup, &Still)
}

fn start(argv: &[&str]) -> Hosted {
    started(argv, Path::new("/")).unwrap()
}

/// Output read until it holds `wanted`; all of it.
fn read_until(hosted: &Hosted, wanted: &str) -> String {
    let mut text = Vec::new();
    give_up::until(|gave_up| {
        let mut buffer = [0u8; 4096];
        while let Ok(count @ 1..) = hosted.read(&mut buffer) {
            text.extend_from_slice(&buffer[..count]);
        }
        let shown = String::from_utf8_lossy(&text).into_owned();
        assert!(!gave_up, "no {wanted:?} in {shown:?}");
        shown.contains(wanted).then_some(shown)
    })
}

/// The read that ended the output, once one did: the first that neither
/// takes bytes nor finds none waiting.
fn output_end(hosted: &Hosted) -> io::Result<usize> {
    give_up::wait_for("the end of the output", || {
        match hosted.read(&mut [0u8; 4096]) {
            Ok(1..) => None,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
            end => Some(end),
        }
    })
}

/// Whether `read` is the end of the output as the daemon takes it: zero
/// bytes, as a macOS master reads once the command's side has closed, or
/// the error `pty::output_ended` names, as Linux's EIO is.
fn is_output_end(read: &io::Result<usize>) -> bool {
    match read {
        Ok(count) => *count == 0,
        Err(error) => pty::output_ended(error),
    }
}

fn ended(hosted: &mut Hosted) -> ExitStatus {
    give_up::wait_for("the command's end", || hosted.try_wait().unwrap())
}

fn signal(number: u32) -> ExitStatus {
    ExitStatus::Signal(NonZeroU32::new(number).unwrap())
}

/// Whether a process with `pid` still runs (or awaits its reaping).
fn running(pid: u32) -> bool {
    process::start_time(pid).unwrap().is_some()
}

#[test]
fn input_reaches_the_command_and_its_output_ends_with_its_exit() {
    let mut hosted = start(&[
        "sh",
        "-c",
        "printf 'ready\\n'; read line; echo \"got:$line\"; exit 7",
    ]);
    assert!(running(hosted.pid()));
    read_until(&hosted, "ready");
    assert_eq!(hosted.write(b"hi\n").unwrap(), 3);
    read_until(&hosted, "got:hi");
    assert_eq!(ended(&mut hosted), ExitStatus::Command(7));
    let end = output_end(&hosted);
    assert!(is_output_end(&end), "{end:?}");
    assert_eq!(hosted.try_wait().unwrap(), Some(ExitStatus::Command(7)));
    assert!(hosted.wait_readable(Vec::new(), Duration::ZERO));
    hosted.finish().unwrap();
}

#[test]
fn the_terminal_has_its_size_and_takes_a_resize() {
    let mut hosted = start(&["sh", "-c", "stty size; read line; stty size"]);
    read_until(&hosted, "24 80");
    hosted.resize(30, 100).unwrap();
    hosted.write(b"\n").unwrap();
    read_until(&hosted, "30 100");
    assert_eq!(ended(&mut hosted), ExitStatus::Command(0));
}

/// The command learns the session's terminal: this process, standing in
/// for the daemon, and the terminal's device.
#[test]
fn the_command_is_given_the_sessions_terminal() {
    let script = format!("echo \"[${TERMINAL_VARIABLE}]\"");
    let mut hosted = start(&["sh", "-c", &script]);
    let text = read_until(&hosted, "]");
    let (_, rest) = text.split_once('[').unwrap();
    let (named, _) = rest.split_once(']').unwrap();
    let terminal: SessionTerminal = named.parse().unwrap();
    assert_eq!(terminal.daemon_pid, std::process::id());
    assert_ne!(terminal.device, 0);
    assert_eq!(ended(&mut hosted), ExitStatus::Command(0));
}

#[test]
fn a_missing_command_is_not_found() {
    let failure = started(&["climon2-no-such-command"], Path::new("/")).err();
    assert_eq!(
        failure,
        Some(StartFailure {
            status: 127,
            message: "command not found",
        })
    );
}

#[test]
fn a_command_that_cannot_be_executed_is_126() {
    let folder = tempfile::tempdir().unwrap();
    let failure = started(&[folder.path().to_str().unwrap()], Path::new("/")).err();
    assert_eq!(
        failure,
        Some(StartFailure {
            status: 126,
            message: "command cannot be executed",
        })
    );
}

#[test]
fn an_inaccessible_working_directory_is_126() {
    let folder = tempfile::tempdir().unwrap();
    let failure = started(&["true"], &folder.path().join("missing")).err();
    assert_eq!(
        failure,
        Some(StartFailure {
            status: 126,
            message: "command working directory is not accessible",
        })
    );
}

#[test]
fn a_startup_socket_beside_no_folder_fails_the_start() {
    let folder = tempfile::tempdir().unwrap();
    let socket = folder.path().join("missing").join("s.sock");
    let failure = Startup::bind(&socket, "id", Still.now()).err();
    assert_eq!(
        failure,
        Some(StartFailure {
            status: 125,
            message: "cannot bind command startup socket",
        })
    );
}

/// One wait covers the terminal and the caller's own handles (#1461): it ends
/// once either is ready, and goes on listening to the others once a hang-up
/// closed the terminal. Without a timeout, a wait that missed what it watches
/// would never end.
#[test]
fn a_wait_ends_on_output_or_on_another_handle() {
    let mut hosted = start(&["sh", "-c", "read line; printf 'got\\n'; exec sleep 600"]);
    let folder = tempfile::tempdir_in(runtime::temp_root()).unwrap();
    let path = folder.path().join("s.sock");
    let listener = runtime::bind(&path).unwrap();
    let watched = || vec![Watch::new(&listener, Interest::Read)];
    // The line's echo is output too.
    hosted.write(b"\n").unwrap();
    hosted.wait(watched(), Duration::MAX);
    assert_ne!(hosted.read(&mut [0; 64]).unwrap(), 0);
    let _client = SocketStream::connect(&path).unwrap();
    hosted.wait(watched(), Duration::MAX);
    hosted.hang_up().unwrap();
    hosted.wait(watched(), Duration::MAX);
    assert_eq!(ended(&mut hosted), signal(1));
    hosted.end_hangup().unwrap();
}

/// The terminal took all the input it holds for a command that does not read:
/// each wait for room ends once the command reads, until all of it arrived
/// (#2251). Without a timeout, a wait that missed the room would never end.
#[test]
fn a_wait_for_room_ends_once_the_command_reads() {
    const MUCH: usize = 512 * 1024;
    let script = format!(
        "stty raw -echo; echo ready; until [ -e go ]; do sleep 0.01; done
        head -c {MUCH} | wc -c; exec sleep 600"
    );
    let folder = tempfile::tempdir().unwrap();
    let mut hosted = started(&["sh", "-c", &script], folder.path()).unwrap();
    read_until(&hosted, "ready");
    let input = vec![b'p'; MUCH];
    let mut sent = 0;
    let mut write = |hosted: &mut Hosted| match hosted.write(&input[sent..]) {
        Ok(count) => {
            sent += count;
            Some(sent == MUCH)
        }
        Err(error) => {
            assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
            None
        }
    };
    while write(&mut hosted).is_some() {}
    std::fs::write(folder.path().join("go"), "").unwrap();
    while write(&mut hosted) != Some(true) {
        hosted.wait_for_room(Vec::new(), Duration::MAX);
    }
    read_until(&hosted, &MUCH.to_string());
}

/// A command that closed its terminal and goes on: nothing waits to be read,
/// so a wait is not ended by it, only by what a process prints there again,
/// be it a job that kept the terminal open or the command once it opened it
/// anew. The output ends with the command (#1909). The command holds `go`
/// open for writing too, so its second read never ends at the first line's
/// writer closing late.
#[test]
fn a_command_that_closed_its_terminal_has_output_again_until_it_ends() {
    let script = "mkfifo job go
        (read line < job; echo job; exec <&- >&- 2>&-; : > closed) &
        exec 3<>go <&- >&- 2>&-
        read line <&3; echo again > /dev/tty
        read line <&3; exit 7";
    let folder = tempfile::tempdir().unwrap();
    let mut hosted = started(&["sh", "-c", script], folder.path()).unwrap();
    let tell = |pipe: &str| {
        let pipe = folder.path().join(pipe);
        give_up::wait_for("the command's pipe", || pipe.exists().then_some(()));
        std::fs::write(pipe, "\n").unwrap();
    };
    tell("job");
    read_until(&hosted, "job");
    // Nothing has the terminal open any more, yet nothing ended.
    let closed = folder.path().join("closed");
    give_up::wait_for("the job to close the terminal", || {
        closed.exists().then_some(())
    });
    let mut bytes = [0; 64];
    let nothing = hosted.read(&mut bytes).unwrap_err();
    assert_eq!(nothing.kind(), io::ErrorKind::WouldBlock);
    tell("go");
    // A wait may end early with nothing to read, as one did on macOS.
    let count = loop {
        hosted.wait(Vec::new(), Duration::MAX);
        match hosted.read(&mut bytes) {
            Ok(count) => break count,
            Err(error) => assert_eq!(error.kind(), io::ErrorKind::WouldBlock),
        }
    };
    assert_eq!(&bytes[..count], b"again\r\n");
    tell("go");
    assert_eq!(ended(&mut hosted), ExitStatus::Command(7));
    let end = output_end(&hosted);
    assert!(is_output_end(&end), "{end:?}");
}

/// Hanging up closes the terminal: its command gets SIGHUP and ends, and its
/// status is the one the hang-up's end reports. With no terminal left there
/// is nothing to wait on or resize, and input is dropped.
#[test]
fn a_hang_up_ends_the_command_with_sighup() {
    let mut hosted = start(&["sh", "-c", "printf 'ready\\n'; exec sleep 600"]);
    read_until(&hosted, "ready");
    assert!(hosted.breaker().is_none());
    hosted.observe_jobs().unwrap();
    hosted.hang_up().unwrap();
    assert!(!hosted.wait_readable(Vec::new(), Duration::ZERO));
    hosted.resize(30, 100).unwrap();
    assert_eq!(hosted.write(b"dropped").unwrap(), 7);
    assert_eq!(ended(&mut hosted), signal(1));
    assert_eq!(hosted.end_hangup().unwrap(), signal(1));
}

/// A command that ignores SIGHUP outlives the hang-up's grace; its end kills
/// it, and every member of its terminal session, and reaps it. The command is
/// no shell that waits for the other member: killed first, that one would let
/// the shell end by itself (#2159).
#[test]
fn the_end_of_a_hang_up_kills_what_ignores_it() {
    let mut hosted = start(&[
        "sh",
        "-c",
        "trap '' HUP; sleep 600 & printf 'ready\\n'; exec sleep 600",
    ]);
    read_until(&hosted, "ready");
    let pid = hosted.pid();
    hosted.hang_up().unwrap();
    assert_eq!(hosted.end_hangup().unwrap(), signal(9));
    assert!(!running(pid));
    assert_eq!(hosted.try_wait().unwrap(), Some(signal(9)));
}

/// A command still running when the terminal is dropped is killed and
/// reaped with it.
#[test]
fn dropping_a_running_command_kills_and_reaps_it() {
    let hosted = start(&["sh", "-c", "trap '' HUP; printf 'ready\\n'; exec sleep 600"]);
    read_until(&hosted, "ready");
    let pid = hosted.pid();
    drop(hosted);
    assert!(!running(pid));
}

/// Sets this process's soft descriptor limit; the one it replaced.
fn limit_descriptors(soft: libc::rlim_t) -> libc::rlim_t {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes only `limit`.
    let read = unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) };
    assert_eq!(read, 0, "{}", io::Error::last_os_error());
    let replaced = std::mem::replace(&mut limit.rlim_cur, soft);
    // SAFETY: setrlimit only reads `limit`.
    let set = unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) };
    assert_eq!(set, 0, "{}", io::Error::last_os_error());
    replaced
}

/// Drops a running command that ignores SIGHUP while this process may open
/// no descriptor, then says whether the command is still a child to reap.
#[test]
#[ignore = "owned subprocess fixture"]
fn dropping_fixture() {
    let hosted = start(&["sh", "-c", "trap '' HUP; printf 'ready\\n'; exec sleep 600"]);
    read_until(&hosted, "ready");
    let pid = hosted.pid();
    let replaced = limit_descriptors(0);
    drop(hosted);
    limit_descriptors(replaced);
    let reaped = process::unix::try_wait(pid).map_err(|error| error.raw_os_error());
    println!("\nreaped {}", reaped == Err(Some(libc::ECHILD)));
}

/// #1881: with no descriptor left, Linux cannot list the session's processes
/// to kill them. The drop still kills and reaps the command, where it used
/// to wait for ever for one that ignores SIGHUP. In a process of its own, as
/// the limit is the whole process's.
#[test]
fn issue1881_a_drop_that_cannot_list_the_session_still_kills_and_reaps_the_command() {
    let mut fixture = Command::new(std::env::current_exe().unwrap())
        .args(fixture::fixture_args("dropping_fixture"))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let ended = give_up::poll_for(|| fixture.try_wait().unwrap());
    let _ = fixture.kill();
    let output = fixture.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(ended.is_some(), "the drop never ended: {text}");
    assert!(text.contains("\nreaped true\n"), "{text}");
}

#[test]
fn a_unix_console_has_no_ctrl_break() {
    const { assert!(!pty::CTRL_BREAK) };
}
