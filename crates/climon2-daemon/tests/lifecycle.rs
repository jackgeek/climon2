use climon2_core::{
    hello::{HelloExtensions, Lifecycle},
    protocol::{HelloReply, HelloRequest, read_frame, write_frame},
};
use climon2_platform::{daemon, process, runtime::RuntimeDirectory};
use climon2_test_term::{TempHome, give_up, hook_clock::StillClock};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Daemon wire revision 1, the only protocol after hello, through this harness.
mod revision1;

const ID: &str = "01234567-89ab-4cde-8fab-0123456789ab";
/// This test binary's arguments to run [`fixture_child`] in a terminal. With
/// one test thread libtest never prints into the terminal that the fixture
/// "has been running for over 60 seconds", as it does on a loaded host
/// (#1576); quiet, it prints no test name either.
const FIXTURE_ARGS: [&str; 6] = [
    "--exact",
    "fixture_child",
    "--ignored",
    "--nocapture",
    "--test-threads=1",
    "--quiet",
];
/// The release this build is, as the CLI passes it to every daemon it starts.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Test-only fixtures live in climon2-fixtures and are built beside this test binary (ADR 0004).
fn daemon_fixture() -> PathBuf {
    let path = std::env::current_exe()
        .unwrap()
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .join("climon2-daemon-fixture");
    assert!(
        path.is_file(),
        "missing {}; run cargo test --workspace",
        path.display()
    );
    path
}

/// #17: malformed private invocation is a sanitized wrapper failure.
#[test]
fn malformed_daemon_invocation_is_own_failure_with_no_stdout() {
    for args in [
        vec![],
        vec!["--secret\nvalue"],
        vec!["--exec-command"],
        // Windows' Ctrl+Break helper (#326) does not exist on Unix.
        vec!["--break-console", "1"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_climon2-daemon"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(125));
        assert!(output.stdout.is_empty());
        assert!(
            !output
                .stderr
                .windows(b"secret".len())
                .any(|bytes| bytes == b"secret")
        );
    }
}

struct Session {
    directory: TempHome,
    socket: PathBuf,
    metadata: PathBuf,
    startup_socket: PathBuf,
    /// The file the daemon's timers clock reads ([`Prepared::new`]).
    timers: PathBuf,
    pid: u32,
}

impl Session {
    /// Lets a held fixture check its size, then waits until the fixture has
    /// checked that it started at the session's 91x37. Its start is not
    /// bounded: a client that changes the terminal's size before this fails
    /// that check, and the fixture exits 101. So [`Self::configured`] waits
    /// for this before it returns any session whose fixture checks its size
    /// (#1844), and no test can change that size first.
    fn size_checked(&self) {
        fs::write(self.directory.path().join("size-check"), b"").unwrap();
        wait_file(&self.directory.path().join("size-checked"));
    }

    /// Stands the daemon's running timers clock ([`Prepared::new`]) still
    /// where it reads now, and waits until the daemon reads it so: its log
    /// keeps a hello probe's deadline at 0 ms on it. A clock that already
    /// stands still ([`timed`]) is left as it is. A test calls this before
    /// whatever commits the session's termination, so that no deadline,
    /// the hang-up grace among them, runs out in real time, however loaded
    /// the host, until [`Self::pass_grace`] moves the clock (#1811).
    fn stand_timers(&self) {
        if fs::read_to_string(&self.timers).unwrap().starts_with('=') {
            return;
        }
        let staged = self.timers.with_extension("new");
        fs::write(&staged, "=0").unwrap();
        fs::rename(&staged, &self.timers).unwrap();
        advertised(self);
        logged(
            self.directory.path(),
            "test hook: hello kept at 0 ms on a clock standing still",
        );
    }

    /// Moves a timers clock that stands still ten seconds on: a failed test's
    /// daemon else keeps to its hang-up grace until the give-up, and
    /// outlives a test program ended before that.
    fn pass_ten_seconds(&self) {
        let held = fs::read_to_string(&self.timers).unwrap_or_default();
        let still = held.strip_prefix('=').and_then(|ms| ms.parse::<u64>().ok());
        if let Some(now) = still {
            let staged = self.timers.with_extension("new");
            let _ = fs::write(&staged, format!("={}", now + 10_000));
            let _ = fs::rename(&staged, &self.timers);
        }
    }

    /// Once the session's termination commits, which hangs up a running
    /// command, moves the daemon's timers clock a whole hang-up grace on:
    /// the hang-up then ends at once, the product's five seconds passed on
    /// that clock and not in real time (#1844). The clock stands still
    /// ([`timed`], [`Self::stand_timers`]) from before the termination's
    /// cause, so the grace cannot end, and the daemon with it, before
    /// [`terminating`] sees the termination committed.
    fn pass_grace(&self) {
        let held = fs::read_to_string(&self.timers).unwrap();
        assert!(
            held.starts_with('='),
            "the timers clock runs: stand it still before the termination (Session::stand_timers)"
        );
        terminating(self);
        let grace = u64::try_from(climon2_core::protocol::HANGUP_GRACE.as_millis()).unwrap();
        let millis: u64 = held[1..].parse().unwrap();
        let staged = self.timers.with_extension("new");
        fs::write(&staged, format!("={}", millis + grace)).unwrap();
        fs::rename(&staged, &self.timers).unwrap();
    }

    fn start(mode: &str) -> Self {
        Self::configured(mode, |_, _| {})
    }

    /// A session that must start: a failed readiness wait keeps its evidence
    /// (#158) before anything else can end the test. An `ignore-hup`
    /// session's command already ignores SIGHUP when it returns.
    fn configured(mode: &str, configure: impl FnOnce(&mut Command, &Path)) -> Self {
        let (session, readiness, wait) = Self::launch(mode, configure, false, false);
        if !matches!(readiness, Ok(daemon::Readiness::Ready)) {
            let home = session.directory.path();
            let log = home.join(format!("logs/{ID}/daemon.log"));
            eprintln!("daemon log: {:?}", fs::read_to_string(&log));
            let report = wait.describe(&readiness);
            eprintln!("{report}");
            keep_evidence(&report, &log);
            assert_startup_command_gone(home);
        }
        assert_eq!(readiness.unwrap(), daemon::Readiness::Ready);
        if checks_size(mode) {
            session.size_checked();
        }
        if mode == "ignore-hup" {
            // The command must ignore SIGHUP before any test ends the session,
            // or the hang-up ends it rather than the SIGKILL the test expects
            // (#1574).
            let ignored = session.directory.path().join("hup-ignored");
            give_up::wait_for("the command to ignore SIGHUP", || {
                ignored.exists().then_some(())
            });
        }
        session
    }

    /// A session that may fail to start, as some tests expect.
    fn attempt(
        mode: &str,
        configure: impl FnOnce(&mut Command, &Path),
        bad_cwd: bool,
        missing: bool,
    ) -> (Self, io::Result<daemon::Readiness>) {
        let (session, readiness, _) = Self::launch(mode, configure, bad_cwd, missing);
        if !matches!(readiness, Ok(daemon::Readiness::Ready)) {
            assert_startup_command_gone(session.directory.path());
        }
        (session, readiness)
    }

    fn launch(
        mode: &str,
        configure: impl FnOnce(&mut Command, &Path),
        bad_cwd: bool,
        missing: bool,
    ) -> (Self, io::Result<daemon::Readiness>, ReadinessWait) {
        let (prepared, command) = Prepared::new(mode, configure, bad_cwd);
        let Prepared {
            directory,
            home,
            socket,
            metadata,
            startup_socket,
        } = prepared;
        let timers = home.join(TIMERS);
        let spawning = give_up::evidence_time();
        let pending = daemon::spawn(command, |command, fd| {
            command_tail(command, fd, &home, mode, missing);
        })
        .unwrap();
        let pid = pending.id();
        let spawned = give_up::evidence_time();
        let readiness = pending.wait_ready(&[&metadata, &socket]);
        let wait = ReadinessWait {
            pid,
            spawning,
            spawned,
            answered: give_up::evidence_time(),
        };
        let pid = if matches!(readiness, Ok(daemon::Readiness::Ready)) {
            pid
        } else {
            0
        };
        (
            Self {
                directory,
                socket,
                metadata,
                startup_socket,
                timers,
                pid,
            },
            readiness,
            wait,
        )
    }

    fn connect(&self) -> UnixStream {
        let mut stream = UnixStream::connect(&self.socket).unwrap();
        give_up::limit_reads(&stream);
        send_hello(&mut stream);
        receive_hello(&mut stream);
        stream
    }

    /// Ends a session whose command still runs by SIGTERM, for a test that
    /// attaches nothing, then as [`Self::finish`]: once the termination
    /// commits, the hang-up grace passes on the timers clock.
    fn terminate(&mut self) {
        self.stand_timers();
        assert_eq!(unsafe { libc::kill(self.pid as i32, libc::SIGTERM) }, 0);
        self.pass_grace();
        self.finish();
    }

    fn finish(&mut self) {
        let fixture = fs::read_to_string(self.directory.path().join("fixture-pid"))
            .ok()
            .and_then(|pid| pid.parse::<u32>().ok());
        let status = exited(std::mem::take(&mut self.pid));
        assert_eq!(
            status.map(|status| status.code().ok()),
            Some(Some(0)),
            "daemon log: {:?}",
            fs::read_to_string(self.directory.path().join(format!("logs/{ID}/daemon.log")))
        );
        assert!(!self.metadata.exists());
        assert!(!self.socket.exists());
        assert_eq!(
            fs::read_dir(self.directory.path().join("sessions"))
                .unwrap()
                .count(),
            0
        );
        if let Some(pid) = fixture {
            assert!(
                process::start_time(pid).unwrap().is_none(),
                "fixture process survived"
            );
        }
        if let Ok(pid) = fs::read_to_string(self.directory.path().join("descendant-pid")) {
            let pid: u32 = pid.parse().unwrap();
            let gone =
                give_up::poll_for(|| process::start_time(pid).unwrap().is_none().then_some(()));
            assert!(gone.is_some(), "descendant survived");
        }
        assert!(!self.startup_socket.exists());
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.pid != 0 {
            unsafe {
                libc::kill(self.pid as i32, libc::SIGTERM);
            }
            exited_while(self.pid, || self.pass_ten_seconds());
        }
    }
}

/// The test's side of one readiness wait (#158): the signal waited for is the
/// daemon's reply on the readiness pipe, which `wait_ready` reads.
struct ReadinessWait {
    pid: u32,
    /// `daemon::spawn` was called; its readiness deadline starts just after.
    spawning: SystemTime,
    /// `daemon::spawn` returned: the daemon had exec'd.
    spawned: SystemTime,
    /// `wait_ready` returned.
    answered: SystemTime,
}

impl ReadinessWait {
    fn describe(&self, readiness: &io::Result<daemon::Readiness>) -> String {
        let since = |time: SystemTime| {
            time.duration_since(self.spawning)
                .unwrap_or_default()
                .as_millis()
        };
        format!(
            "readiness wait for daemon pid {}, on its readiness pipe reply:\n\
             spawn called   {}\n\
             spawn returned {} (+{} ms)\n\
             wait returned  {} (+{} ms): {readiness:?}\n",
            self.pid,
            utc(self.spawning),
            utc(self.spawned),
            since(self.spawned),
            utc(self.answered),
            since(self.answered),
        )
    }
}

/// Keeps a failed readiness wait's evidence where CI uploads it (#158): the
/// wait's timestamps and the daemon's log, under the test's own name in
/// `CLIMON2_TEST_EVIDENCE`. Without that variable the panic output is all.
fn keep_evidence(wait: &str, log: &Path) {
    let Some(root) = std::env::var_os("CLIMON2_TEST_EVIDENCE") else {
        return;
    };
    let name = thread::current()
        .name()
        .unwrap_or("unnamed")
        .replace("::", "-");
    let directory = Path::new(&root).join(format!("lifecycle-{name}"));
    let _ = fs::create_dir_all(&directory);
    let _ = fs::write(directory.join("readiness-wait.txt"), wait);
    let _ = fs::copy(log, directory.join("daemon.log"));
}

/// `time` in UTC as daemon.log writes it, to the microsecond.
fn utc(time: SystemTime) -> String {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs();
    let (days, of_day) = (seconds / 86_400, seconds % 86_400);
    // Howard Hinnant's civil_from_days, for days since 1970-01-01.
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let of_era = shifted % 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:06}Z",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60,
        since.subsec_micros()
    )
}

/// Reaps the daemon; one still running when give-up code gives up is
/// killed and reaped instead, so a wedged daemon fails its test rather than
/// hanging it (and with it, every mutation run).
fn exited(pid: u32) -> Option<climon2_core::exit::ExitStatus> {
    exited_while(pid, || {})
}

/// As [`exited`], doing `step` before each look.
fn exited_while(pid: u32, step: impl Fn()) -> Option<climon2_core::exit::ExitStatus> {
    let status = give_up::poll_for(|| {
        step();
        process::unix::try_wait(pid).unwrap()
    });
    if status.is_none() {
        unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        let _ = process::unix::wait(pid);
    }
    status
}

struct Prepared {
    directory: TempHome,
    home: PathBuf,
    socket: PathBuf,
    metadata: PathBuf,
    startup_socket: PathBuf,
}

impl Prepared {
    fn new(
        mode: &str,
        configure: impl FnOnce(&mut Command, &Path),
        bad_cwd: bool,
    ) -> (Self, Command) {
        let prefix = if mode == "long-paths" {
            format!("daemon-{}", "long".repeat(30))
        } else {
            "daemon-".into()
        };
        let directory = tempfile::Builder::new().prefix(&prefix).tempdir().unwrap();
        let home = fs::canonicalize(directory.path()).unwrap();
        let directory = TempHome::new(directory, &home);
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).unwrap();
        let runtime = RuntimeDirectory::prepare(&home).unwrap();
        let standard_socket = runtime.socket_path(&ID.parse().unwrap()).unwrap();
        let startup_socket = standard_socket.with_extension("exec");
        let socket = if mode == "long-paths" {
            runtime
                .path()
                .join("s".repeat(103 - runtime.path().as_os_str().as_encoded_bytes().len() - 1))
        } else {
            standard_socket
        };
        let metadata = home.join("sessions").join(format!("{ID}.pty"));
        let cwd = if mode == "literal" {
            let cwd = home.join("cwd space --literal é");
            fs::create_dir(&cwd).unwrap();
            cwd
        } else {
            home.clone()
        };
        let executable = if mode == "long-paths" {
            let executable = home.join("climon2-daemon");
            climon2_test_term::copy_executable(
                Path::new(env!("CARGO_BIN_EXE_climon2-daemon")),
                &executable,
            );
            executable
        } else {
            PathBuf::from(env!("CARGO_BIN_EXE_climon2-daemon"))
        };
        let mut command = Command::new(executable);
        command.args(["--session-id", ID, "--version", VERSION, "--cli-pid", "1"]);
        command.args(["--lifetime", "ordinary"]);
        command
            .arg("--home")
            .arg(&home)
            .arg("--socket")
            .arg(&socket);
        command
            .arg("--cwd")
            .arg(if bad_cwd {
                home.join("missing-cwd")
            } else {
                cwd
            })
            .args(if mode == "zero-size" {
                ["--cols", "0", "--rows", "0"]
            } else {
                ["--cols", "91", "--rows", "37"]
            });
        command.env("DAEMON_FIXTURE_MODE", mode).env_remove("SHELL");
        command.env("DAEMON_REPORT", home.join("report"));
        command.envs(give_up::session_limits());
        // A running timers clock, as the system's until a test moves it
        // ([`Session::pass_grace`]); [`timed`] stands it still instead.
        fs::write(home.join(TIMERS), "0").unwrap();
        command.env(TIMERS_CLOCK, home.join(TIMERS));
        configure(&mut command, &home);
        (
            Self {
                directory,
                home,
                socket,
                metadata,
                startup_socket,
            },
            command,
        )
    }
}

/// The daemon's timers clock's hook variable (`climon2_daemon::timers`).
const TIMERS_CLOCK: &str = "CLIMON2_DAEMON_TIMERS_CLOCK";
/// The file in a session's home that variable names.
const TIMERS: &str = "timers";

/// Whether the command of a session of `mode` is [`fixture_child`] checking
/// that it started at 91x37: every mode [`command_tail`] runs it for but
/// `zero-size`.
fn checks_size(mode: &str) -> bool {
    ![
        "zero-size",
        "cannot-run",
        "silent",
        "holds-terminal",
        "closes-terminal",
        "job-control",
        "literal",
    ]
    .contains(&mode)
}

/// Waits until the hello `state` reports the session terminating.
fn terminating(session: &Session) {
    give_up::wait_for("termination to commit", || {
        (advertised_state(session).0 == Lifecycle::Terminating).then_some(())
    });
}

/// The documented notification assembly limits, unless the test gave its
/// own.
const ASSEMBLY: [&str; 6] = [
    "--assembly-records",
    "32",
    "--assembly-bytes",
    "65536",
    "--assembly-ms",
    "5000",
];

/// The documented largest clipboard copy, in units of 1,024 bytes, unless
/// the test gave its own.
const CLIPBOARD: [&str; 2] = ["--clipboard-kib", "1024"];

/// Closes its terminal, then does as the test asks through the pipe `go`:
/// prints a line on the terminal, which it opens again for that alone, or
/// exits 7. It records its process ID, as [`fixture_child`] does, once the
/// terminal is closed. It holds `go` open for writing too: opened anew for
/// each word, `go` could still have the last word's writer, whose close then
/// read as the end of the words, and the command ended.
const CLOSES_TERMINAL: &str = "mkfifo go; exec 3<>go <&- >&- 2>&-; \
     printf %s $$ > pid.new; mv pid.new fixture-pid; \
     while read -r word <&3; do \
         [ \"$word\" = exit ] && exit 7; \
         echo \"$word\" > /dev/tty; \
     done";

/// Records its process ID as [`fixture_child`] does, then holds the
/// terminal open beside a background job.
const HOLDS_TERMINAL: &str = "trap '' HUP; printf %s $$ > pid.new; mv pid.new fixture-pid; \
     sleep 120 & exec sleep 120";

fn command_tail(command: &mut Command, fd: u32, home: &Path, mode: &str, missing: bool) {
    if !command.get_args().any(|argument| argument == ASSEMBLY[0]) {
        command.args(ASSEMBLY);
    }
    if !command.get_args().any(|argument| argument == CLIPBOARD[0]) {
        command.args(CLIPBOARD);
    }
    command.args([
        "--scrollback-max-rows",
        mode.strip_prefix("retain-").unwrap_or("10000"),
        "--readiness-fd",
        &fd.to_string(),
        "--",
    ]);
    if missing {
        command.arg(home.join("missing-command"));
    } else if mode == "cannot-run" {
        command.arg(home.join("not-executable"));
    } else if mode == "silent" {
        // Not the libtest fixture, which prints its harness lines: nothing at all.
        command.args(["sleep", "120"]);
    } else if mode == "holds-terminal" {
        // Prints nothing either, and leaves a job on the terminal; both ignore SIGHUP.
        command.args(["sh", "-c", HOLDS_TERMINAL]);
    } else if mode == "closes-terminal" {
        // Goes on without its terminal, which nothing else has open.
        command.args(["sh", "-c", CLOSES_TERMINAL]);
    } else if mode == "job-control" {
        command.args(["bash", "--norc", "--noprofile", "-i"]);
    } else if mode == "literal" {
        command.arg(daemon_fixture());
        command.args(["", "space argument", "--looks-like-option"]);
        use std::os::unix::ffi::OsStringExt;
        command.arg(std::ffi::OsString::from_vec(b"invalid-\xff".to_vec()));
    } else {
        command.arg(std::env::current_exe().unwrap());
        command.args(FIXTURE_ARGS);
    }
}

/// The frozen hello request's bytes.
fn hello_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    let hello = HelloRequest { protocol: 1 }.to_frame().unwrap();
    write_frame(&mut bytes, &hello).unwrap();
    bytes
}

/// Sends the frozen hello request.
fn send_hello(stream: &mut UnixStream) {
    stream.write_all(&hello_bytes()).unwrap();
}

/// The daemon's frozen hello reply.
fn receive_hello(stream: &mut impl Read) -> HelloReply {
    HelloReply::from_frame(&read_frame(stream).unwrap()).unwrap()
}

/// The release bytes of a 91x37 presentation, then the cursor placed at
/// `row` and `col`.
fn release_at(row: u16, col: u16) -> Vec<u8> {
    let mut bytes = climon2_vt::Presentation::new(91, 37).release();
    bytes.extend(format!("\x1b[{row};{col}H").bytes());
    bytes
}

/// Waits for a fixture's marker file. Fixtures write theirs after their own
/// output, which a loaded host can take well over five seconds to produce.
fn wait_file(path: &Path) {
    let reached = climon2_test_term::give_up::poll_for(|| path.exists().then_some(()));
    assert!(reached.is_some(), "{} never appeared", path.display());
}

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .filter(|bytes| *bytes == needle)
        .count()
}

/// What the session's hello reply advertises now.
fn advertised(session: &Session) -> HelloExtensions {
    let mut probe = UnixStream::connect(&session.socket)
        .unwrap_or_else(|error| panic!("{error}; daemon log: {}", daemon_log(session)));
    give_up::limit_reads(&probe);
    send_hello(&mut probe);
    HelloExtensions::from_body(read_frame(&mut probe).unwrap().body())
}

fn advertised_state(session: &Session) -> (Lifecycle, u32, bool) {
    let extensions = advertised(session);
    let capabilities = extensions.capabilities.valid().unwrap();
    assert!(capabilities.supports_attach() && capabilities.supports_kill());
    assert!(capabilities.supports_state());
    let state = extensions.state.valid().unwrap();
    (state.lifecycle(), state.attachments(), state.controlled())
}

fn wait_contents(path: &Path, done: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    give_up::until(|gave_up| {
        let contents = fs::read(path).unwrap_or_default();
        if done(&contents) {
            return Some(contents);
        }
        assert!(
            !gave_up,
            "{} stayed {:?}",
            path.display(),
            String::from_utf8_lossy(&contents)
        );
        None
    })
}

/// Waits for the `zero-size` fixture, which starts at the 80x24 fallback,
/// to report its initial size, so a later grant resizes its terminal.
fn zero_size_started(session: &Session) {
    let report = session.directory.path().join("initial-size");
    wait_contents(&report, |size| size == b"80x24");
}

fn wait_line(session: &Session, line: &str) {
    let path = session.directory.path().join("lines");
    wait_contents(&path, |contents| {
        String::from_utf8_lossy(contents)
            .lines()
            .any(|seen| seen == line)
    });
}

/// Whether `pid` still has a descriptor open on `target`.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn holds(pid: u32, target: &Path) -> bool {
    fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .filter_map(|entry| fs::read_link(entry.unwrap().path()).ok())
        .any(|link| link == target)
}

/// #133 / ADR 0005: a real daemon records where it was created, its machine
/// and on Linux its PID namespace, as this process reads its own.
#[test]
fn issue133_a_daemon_records_its_origin() {
    let mut session = Session::start("exit");
    let bytes = fs::read(&session.metadata).unwrap();
    let metadata =
        climon2_core::metadata::SessionMetadata::from_json(&session.metadata, &bytes).unwrap();
    let here = climon2_platform::origin::current().unwrap();
    assert_eq!(metadata.daemon_origin, Some(here));
    session.terminate();
}

/// A session started like `c2 exec --detached` would start it. Its fixture
/// ends itself once give-up code gives up, as every fixture does, so a test
/// killed before it ends its session cannot leave that session running
/// forever.
fn kept(mode: &str) -> Session {
    Session::configured(mode, |command, _| keep(command))
}

fn keep(command: &mut Command) {
    *command = replace_option(command, "--lifetime", "kept");
}

/// Appends one command for [`follow_script`] and waits for the fixture to
/// have written its output.
fn script(session: &Session, command: &str) {
    let issued = issue(session, command);
    wait_contents(&session.directory.path().join("acks"), |acks| {
        String::from_utf8_lossy(acks).lines().count() == issued
    });
}

/// Appends one command for [`follow_script`] without waiting for it, and
/// returns how many commands the script now holds.
fn issue(session: &Session, command: &str) -> usize {
    let path = session.directory.path().join("script");
    let mut commands = fs::read_to_string(&path).unwrap_or_default();
    commands.push_str(command);
    commands.push('\n');
    let staged = path.with_extension("tmp");
    fs::write(&staged, &commands).unwrap();
    fs::rename(staged, path).unwrap();
    commands.lines().count()
}

/// The numbers of the `row-NNNN` rows in a restoration, in order.
fn numbered_rows(restored: &[u8]) -> Vec<u32> {
    restored
        .windows(8)
        .filter(|bytes| bytes.starts_with(b"row-") && bytes[4..].iter().all(u8::is_ascii_digit))
        .map(|bytes| std::str::from_utf8(&bytes[4..]).unwrap().parse().unwrap())
        .collect()
}

fn job_pid(home: &Path, job: &str) -> u32 {
    let ready = home.join(format!("job-{job}-ready"));
    let reached = climon2_test_term::give_up::poll_for(|| ready.exists().then_some(()));
    assert!(reached.is_some(), "job {job} never started");
    fs::read_to_string(home.join(format!("job-{job}-pid")))
        .unwrap()
        .parse()
        .unwrap()
}

/// Whether process `pid` is gone, waited for as give-up code waits.
fn wait_gone(pid: u32) -> bool {
    give_up::poll_for(|| process::start_time(pid).unwrap().is_none().then_some(())).is_some()
}

/// What the shell of a `job-control` session and its jobs need.
fn job_control(command: &mut Command) {
    command
        .env("BASH_SILENCE_DEPRECATION_WARNING", "1")
        .env("JOB_FIXTURE", std::env::current_exe().unwrap());
}

/// A `job-control` session on a timers clock that stands still ([`timed`]).
fn timed_job_control_session() -> (Session, StillClock) {
    timed_with("job-control", |command, _| job_control(command))
}

/// [`timed_job_control_session`] whose status clock stands still too
/// ([`revision1::stand_status_clock`]): `revision1::advance` then waits
/// out whole daemon turns at the timers' time the test set.
fn clocked_job_control_session() -> (Session, StillClock) {
    timed_with("job-control", |command, home| {
        job_control(command);
        revision1::stand_status_clock(command, home);
    })
}

/// A session of `mode` whose own deadlines, the hang-up grace, the hello's
/// two seconds and a synchronized update's latch among them, run on the
/// daemon's timers clock (`CLIMON2_DAEMON_TIMERS_CLOCK`), standing still
/// from its start; and that clock, which the test moves.
fn timed(mode: &str) -> (Session, StillClock) {
    timed_with(mode, |_, _| {})
}

fn timed_with(mode: &str, configure: impl FnOnce(&mut Command, &Path)) -> (Session, StillClock) {
    let mut clock = None;
    let session = Session::configured(mode, |command, home| {
        let stopped = StillClock::stopped(home.join(TIMERS));
        command.env(TIMERS_CLOCK, stopped.file());
        clock = Some(stopped);
        configure(command, home);
    });
    (session, clock.unwrap())
}

/// Sets `clock` to `millis` and waits until the daemon's log says that
/// it checked the deadline of `what` at that reading and kept it
/// (`hook_clock::kept`).
fn kept_at(session: &Session, clock: &StillClock, what: &str, millis: u64) {
    kept_in(session.directory.path(), clock, what, millis);
}

/// [`kept_at`] for the daemon whose home is `home`.
fn kept_in(home: &Path, clock: &StillClock, what: &str, millis: u64) {
    clock.set(millis);
    logged(
        home,
        &format!("test hook: {what} kept at {millis} ms on a clock standing still"),
    );
}

/// Waits until the log of the daemon whose home is `home` holds `line`.
fn logged(home: &Path, line: &str) {
    let log = home.join(format!("logs/{ID}/daemon.log"));
    give_up::wait_for(line, || {
        let logged = fs::read_to_string(&log).unwrap_or_default();
        logged.contains(line).then_some(())
    });
}

/// What `session`'s daemon has logged so far: nothing before it logs.
fn daemon_log(session: &Session) -> String {
    let log = session
        .directory
        .path()
        .join(format!("logs/{ID}/daemon.log"));
    fs::read_to_string(log).unwrap_or_default()
}

/// A shell line starting the HUP-ignoring `job-{name}` fixture, `&` for the background.
fn job(name: &str, background: &str) -> String {
    format!(
        "DAEMON_FIXTURE_MODE=job-{name} \"$JOB_FIXTURE\" {} {background}\n",
        FIXTURE_ARGS.join(" ")
    )
}

/// #15/#17: launch failures are reported before ready and never expose command content.
#[test]
fn invalid_cwd_missing_command_and_unsafe_sessions_are_startup_failures() {
    for (bad_cwd, missing, expected) in [(true, false, 126), (false, true, 127)] {
        let (session, readiness) = Session::attempt("exit", |_, _| {}, bad_cwd, missing);
        let daemon::Readiness::Failed { code, message } = readiness.unwrap() else {
            panic!("unexpected ready");
        };
        assert_eq!(code, expected, "{message}");
        assert!(!message.contains('\n'));
        assert!(!message.contains(session.directory.path().to_str().unwrap()));
        assert!(!session.metadata.exists());
        assert!(!session.socket.exists());
        assert!(!session.startup_socket.exists());
    }
    let (session, readiness) = Session::attempt(
        "exit",
        |_, home| {
            fs::create_dir(home.join("sessions")).unwrap();
            fs::set_permissions(home.join("sessions"), fs::Permissions::from_mode(0o755)).unwrap();
        },
        false,
        false,
    );
    assert!(matches!(
        readiness.unwrap(),
        daemon::Readiness::Failed { code: 125, .. }
    ));
    assert_eq!(
        fs::metadata(session.directory.path().join("sessions"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    assert!(!session.socket.exists());
    let (session, readiness) = Session::attempt(
        "cannot-run",
        |_, home| {
            fs::write(home.join("not-executable"), b"secret not executable\n").unwrap();
        },
        false,
        false,
    );
    assert!(matches!(
        readiness.unwrap(),
        daemon::Readiness::Failed { code: 126, .. }
    ));
    assert!(!session.socket.exists());
    assert!(!session.startup_socket.exists());
}

/// Runs the daemon on a readiness pipe owned by this test and never kills it. The CLI's
/// `wait_ready` kills a failed daemon, so only this observes the daemon's own exit.
fn unsupervised(
    mode: &str,
    configure: impl FnOnce(&mut Command, &Path),
    bad_cwd: bool,
) -> (Prepared, Vec<u8>, std::process::ExitStatus) {
    let (prepared, mut command) = Prepared::new(mode, configure, bad_cwd);
    let (readiness, status) = run_unsupervised(&mut command, &prepared, mode);
    (prepared, readiness, status)
}

/// Kills the daemon only if it unexpectedly reports Ready, which never closes the pipe.
fn run_unsupervised(
    command: &mut Command,
    prepared: &Prepared,
    mode: &str,
) -> (Vec<u8>, std::process::ExitStatus) {
    use std::os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    };
    let mut fds = [-1; 2];
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    let (mut reader, writer) =
        unsafe { (fs::File::from_raw_fd(fds[0]), fs::File::from_raw_fd(fds[1])) };
    for fd in fds {
        assert_ne!(
            unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) },
            -1
        );
    }
    let descriptor = writer.as_raw_fd();
    command_tail(command, descriptor as u32, &prepared.home, mode, false);
    unsafe {
        command.pre_exec(move || {
            if libc::fcntl(descriptor, libc::F_SETFD, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    // The hook makes `spawn` fork. On macOS a child forked while another
    // test's thread is initialising libnotify (as `daemon::spawn` does)
    // dies in libnotify's fork handler before it execs: no readiness, no
    // diagnostic. Waiting that out first is what every fork here does.
    process::unix::before_fork();
    let mut child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    drop(writer);
    // A daemon that never answers or never exits is killed once give-up
    // code gives up, which ends the read and the wait below.
    let pid = child.id();
    let _watch = give_up::watch(move || unsafe {
        libc::kill(pid as i32, libc::SIGKILL);
    });
    let mut readiness = Vec::new();
    let mut chunk = [0; 512];
    loop {
        let count = reader.read(&mut chunk).unwrap();
        readiness.extend_from_slice(&chunk[..count]);
        if readiness == b"R" {
            child.kill().unwrap();
        }
        if count == 0 || readiness == b"R" {
            break;
        }
    }
    let status = child.wait().unwrap();
    (readiness, status)
}

fn failed_readiness(code: u32, message: &str) -> Vec<u8> {
    let mut bytes = vec![b'F'];
    bytes.extend(code.to_be_bytes());
    bytes.extend((message.len() as u32).to_be_bytes());
    bytes.extend(message.as_bytes());
    bytes
}

fn assert_startup_command_gone(home: &Path) {
    if let Ok(log) = fs::read_to_string(home.join(format!("logs/{ID}/daemon.log"))) {
        for pid in log
            .split_whitespace()
            .filter_map(|field| field.strip_prefix("command_pid="))
            .filter_map(|pid| pid.parse::<u32>().ok())
        {
            assert!(
                process::start_time(pid).unwrap().is_none(),
                "startup command survived"
            );
        }
    }
}

fn assert_startup_files_removed(prepared: &Prepared) {
    assert!(!prepared.metadata.exists());
    assert!(!prepared.socket.exists());
    assert!(!prepared.startup_socket.exists());
}

/// #15/#17: unsupervised, a failed startup reports its static diagnostic once, removes its own
/// files and the daemon itself exits with the reported code. Real exec failures are covered by
/// the supervised test above; here the helper never runs, so nothing is killed mid-exit.
#[test]
fn startup_failure_reports_cleans_up_and_exits_with_the_reported_code() {
    type Configure = fn(&mut Command, &Path);
    let nothing: Configure = |_, _| {};
    let shared_sessions: Configure = |_, home| {
        fs::create_dir(home.join("sessions")).unwrap();
        fs::set_permissions(home.join("sessions"), fs::Permissions::from_mode(0o755)).unwrap();
    };
    for (mode, configure, bad_cwd, code, message) in [
        (
            "exit",
            nothing,
            true,
            126,
            "command working directory is not accessible",
        ),
        (
            "exit",
            shared_sessions,
            false,
            125,
            "sessions directory is not private or usable",
        ),
    ] {
        let (prepared, readiness, status) = unsupervised(mode, configure, bad_cwd);
        assert_eq!(readiness, failed_readiness(code, message), "{message}");
        assert_eq!(status.code(), Some(code as i32), "{message}");
        assert_startup_files_removed(&prepared);
        assert_startup_command_gone(&prepared.home);
    }
}

/// #15/#17: a session file that already exists is someone else's. Publication fails, and the
/// daemon removes only the temporary it created, leaving the existing file as it was.
#[test]
fn an_existing_session_file_fails_publication_and_is_left_in_place() {
    for taken in ["pty", "publishing"] {
        let name = format!("{ID}.{taken}");
        let (prepared, readiness, status) = unsupervised(
            "exit",
            |_, home| {
                let sessions = home.join("sessions");
                fs::create_dir(&sessions).unwrap();
                fs::set_permissions(&sessions, fs::Permissions::from_mode(0o700)).unwrap();
                fs::write(sessions.join(&name), "theirs").unwrap();
            },
            false,
        );
        assert_eq!(
            readiness,
            failed_readiness(125, "cannot publish session metadata"),
            "{taken}"
        );
        assert_eq!(status.code(), Some(125), "{taken}");
        let sessions = prepared.home.join("sessions");
        let left: Vec<_> = fs::read_dir(&sessions)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(left, std::slice::from_ref(&name), "{taken}");
        assert_eq!(fs::read_to_string(sessions.join(&name)).unwrap(), "theirs");
        assert!(!prepared.socket.exists());
        assert!(!prepared.startup_socket.exists());
        assert_startup_command_gone(&prepared.home);
    }
}

/// #133 / ADR 0014: a daemon started in a home another machine or container owns refuses
/// before anything else: it reports the refusal, exits 125, and creates no session files and
/// starts no command. The record is left as it was.
#[test]
fn issue133_a_daemon_refuses_a_home_another_host_owns() {
    const FOREIGN: &str = r#"{"machine_id":"another-machine","pid_namespace":1}"#;
    let (prepared, readiness, status) = unsupervised(
        "exit",
        |_, home| fs::write(home.join("owner"), FOREIGN).unwrap(),
        false,
    );
    let message = "this climon2 home belongs to another machine or container, or cannot be checked";
    assert_eq!(readiness, failed_readiness(125, message));
    assert_eq!(status.code(), Some(125));
    assert!(!prepared.home.join("sessions").exists());
    assert_startup_files_removed(&prepared);
    assert_startup_command_gone(&prepared.home);
    assert_eq!(
        fs::read_to_string(prepared.home.join("owner")).unwrap(),
        FOREIGN
    );
}

/// #133 / ADR 0014: started by `exec --force` (`--home-owner forced`), a daemon uses a home
/// another host owns: it starts, runs and ends as usual, and leaves the record as it was.
#[test]
fn issue133_a_forced_daemon_uses_a_home_another_host_owns() {
    const FOREIGN: &str = r#"{"machine_id":"another-machine","pid_namespace":1}"#;
    let mut session = Session::configured("exit", |command, home| {
        fs::write(home.join("owner"), FOREIGN).unwrap();
        command.args(["--home-owner", "forced"]);
    });
    assert!(session.metadata.exists());
    let owner = session.directory.path().join("owner");
    session.terminate();
    assert_eq!(fs::read_to_string(owner).unwrap(), FOREIGN);
}

/// The same daemon command with one option's value replaced (Command args are append-only).
fn replace_option(command: &Command, key: &str, value: &str) -> Command {
    let mut arguments: Vec<_> = command.get_args().map(ToOwned::to_owned).collect();
    let index = option_index(&arguments, key);
    arguments[index + 1] = value.into();
    rebuilt(command, arguments)
}

/// The same daemon command without one option and its value.
fn remove_option(command: &Command, key: &str) -> Command {
    let mut arguments: Vec<_> = command.get_args().map(ToOwned::to_owned).collect();
    let index = option_index(&arguments, key);
    arguments.drain(index..=index + 1);
    rebuilt(command, arguments)
}

fn option_index(arguments: &[std::ffi::OsString], key: &str) -> usize {
    arguments
        .iter()
        .position(|argument| argument == key)
        .unwrap()
}

fn rebuilt(command: &Command, arguments: Vec<std::ffi::OsString>) -> Command {
    let mut rebuilt = Command::new(command.get_program());
    rebuilt.args(arguments);
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => rebuilt.env(name, value),
            None => rebuilt.env_remove(name),
        };
    }
    rebuilt
}

/// #17: otherwise valid invocations with a repeated, unknown, zero-PID or relative option, or
/// a missing or unknown `--lifetime`, are invalid daemon invocations: no readiness reply, no
/// session files, exit 125.
#[test]
fn repeated_unknown_zero_pid_and_relative_options_are_invalid_invocations() {
    type Configure = fn(&mut Command, &Path);
    let cases: [Configure; 8] = [
        |command, _| {
            command.args(["--version", VERSION]);
        },
        |command, _| {
            command.args(["--unknown", "value"]);
        },
        |command, _| *command = replace_option(command, "--cli-pid", "0"),
        |command, _| *command = replace_option(command, "--cwd", "."),
        |command, _| *command = replace_option(command, "--lifetime", "persistent"),
        |command, _| *command = remove_option(command, "--lifetime"),
        |command, _| {
            command.args(["--home-owner", "checked"]);
        },
        |command, _| {
            command.args(["--home-owner", "forced", "--home-owner", "forced"]);
        },
    ];
    for configure in cases {
        let (prepared, readiness, status) = unsupervised("early", configure, false);
        assert_eq!(readiness, b"");
        assert_eq!(status.code(), Some(125));
        assert_startup_files_removed(&prepared);
    }
}

/// #600: a daemon that cannot use the annotations `exec` hands it starts no session without
/// them: it reports the failure, which `exec` shows, leaves no file and exits 125.
#[test]
fn a_daemon_that_cannot_use_its_starting_annotations_fails_its_startup() {
    type Configure = fn(&mut Command, &Path);
    let cases: [Configure; 2] = [
        |command, _| {
            command.env("CLIMON2_SESSION_ANNOTATIONS", "api");
        },
        |command, _| {
            let name = r#"{"name":"a\tb","color":null,"note":null}"#;
            command.env("CLIMON2_SESSION_ANNOTATIONS", name);
        },
    ];
    for configure in cases {
        let (prepared, readiness, status) = unsupervised("early", configure, false);
        let message = "cannot set the session's name, colour or note";
        assert_eq!(readiness, failed_readiness(125, message), "{status:?}");
        assert_eq!(status.code(), Some(125));
        assert_startup_files_removed(&prepared);
    }
}

/// What `attempt` gets once the daemon has bound its startup socket (the path
/// appears at bind, before it listens). The daemon binds before it can block
/// on anything the test holds, so the wait ends by events alone: the socket
/// appears, or the daemon ends without it, as the test tells `ended`. The end
/// is read before each attempt, so a socket bound before it is still found.
fn bound<T>(ended: &mpsc::Receiver<()>, mut attempt: impl FnMut() -> io::Result<T>) -> T {
    give_up::wait_for("the daemon's startup socket", || {
        let running = matches!(ended.try_recv(), Err(mpsc::TryRecvError::Empty));
        if let Ok(held) = attempt() {
            return Some(held);
        }
        assert!(
            running,
            "the daemon ended before its startup socket appeared"
        );
        None
    })
}

/// #15/#29: the first startup-socket connection decides the launch: a confirmed 126/127 is
/// reported with its static diagnostic, anything outside the marker protocol is a daemon
/// failure, and the daemon exits with that code leaving no command running.
#[test]
fn startup_confirmation_decides_the_reported_launch_failure() {
    for (reply, code, message) in [
        (&[0, 127][..], 127, "command not found"),
        (&[0, 126][..], 126, "command cannot be executed"),
        (&b""[..], 125, "command startup confirmation failed"),
        (&[0, 9][..], 125, "command startup confirmation failed"),
        (&[7][..], 125, "command startup confirmation failed"),
    ] {
        // Holding the per-user allocation lock keeps the daemon from spawning its helper until
        // this connection is first in the startup socket's backlog.
        let allocation = climon2_platform::pty::allocation().unwrap();
        let (prepared, mut command) = Prepared::new("exit", |_, _| {}, false);
        let startup_socket = prepared.startup_socket.clone();
        let (ended, until_ended) = mpsc::channel::<()>();
        let impostor = thread::spawn(move || {
            let mut stream = bound(&until_ended, || UnixStream::connect(&startup_socket));
            stream.write_all(reply).unwrap();
            drop(stream);
            drop(allocation);
        });
        let (readiness, status) = run_unsupervised(&mut command, &prepared, "exit");
        // The impostor has stopped listening once it connected.
        let _ = ended.send(());
        impostor.join().unwrap();
        assert_eq!(readiness, failed_readiness(code, message), "{reply:?}");
        assert_eq!(status.code(), Some(code as i32));
        assert_startup_files_removed(&prepared);
        assert_startup_command_gone(&prepared.home);
    }
}

/// #15/#29: the startup deadline bounds a launch that never confirms, whether nothing
/// connects (the helper finds no socket) or the first connection stays silent. Behind a
/// silent connection the helper still starts the command, which ignores SIGHUP and never
/// reads: only the failed daemon's kill ends it. The deadline is the product's four
/// seconds on the daemon's start-up clock, which stands still: 1 ms short of them the
/// daemon has checked it and still waits, and at them the launch fails. The clock
/// reaches them behind a silent connection only once the command has started.
#[test]
fn an_unconfirmed_launch_fails_at_the_startup_deadline() {
    for silent in [false, true] {
        // Holding the allocation lock keeps the daemon from spawning its helper until the
        // socket is gone, or this silent connection is first in its backlog.
        let allocation = climon2_platform::pty::allocation().unwrap();
        let mut clock = None;
        let stopped = |command: &mut Command, home: &Path| {
            let stopped = StillClock::stopped(home.join("startup-clock"));
            command.env(daemon::STARTUP_CLOCK, stopped.file());
            clock = Some(stopped);
        };
        let (prepared, mut command) = Prepared::new("ignore-hup", stopped, false);
        let clock = clock.unwrap();
        let home = prepared.home.clone();
        let startup_socket = prepared.startup_socket.clone();
        let (finished, until_finished) = mpsc::channel::<()>();
        let interloper = thread::spawn(move || {
            let held = bound(&until_finished, || {
                if silent {
                    UnixStream::connect(&startup_socket).map(Some)
                } else {
                    fs::remove_file(&startup_socket).map(|()| None)
                }
            });
            drop(allocation);
            // Every reading is 0 until the clock is moved: once the deadline has been
            // kept there, it was set at 0.
            kept_in(&home, &clock, "command start-up", 0);
            kept_in(&home, &clock, "command start-up", 3_999);
            if silent {
                // The helper starts the command behind the silent connection on a time of
                // its own: the deadline passes only once the command ignores SIGHUP.
                wait_file(&home.join("hup-ignored"));
            }
            clock.set(4_000);
            // Until the daemon has ended, or the test has failed.
            let _ = until_finished.recv();
            drop(held);
        });
        let (readiness, status) = run_unsupervised(&mut command, &prepared, "ignore-hup");
        finished.send(()).unwrap();
        interloper.join().unwrap();
        assert_eq!(
            readiness,
            failed_readiness(125, "command startup deadline exceeded"),
            "silent: {silent}"
        );
        assert_eq!(status.code(), Some(125));
        let started = fs::read_to_string(prepared.home.join("fixture-pid"));
        assert_eq!(started.is_ok(), silent, "the command started: {started:?}");
        if let Ok(pid) = started {
            let pid: u32 = pid.parse().unwrap();
            let survived = process::start_time(pid).unwrap().is_some();
            if survived {
                unsafe { libc::kill(pid as i32, libc::SIGKILL) };
            }
            assert!(!survived, "the started command survived the failed startup");
        }
        assert_startup_files_removed(&prepared);
        assert_startup_command_gone(&prepared.home);
    }
}

/// #15/#29: the private exec helper confirms a failed exec as 127 (missing command in a usable
/// cwd) or 126 (not executable, or unusable cwd) and exits with that code.
#[test]
fn exec_helper_confirms_launch_failure_codes_and_exits_with_them() {
    // The socket path must fit SUN_LEN regardless of where the checkout lives.
    let directory = tempfile::Builder::new().prefix("exec-").tempdir().unwrap();
    let home = fs::canonicalize(directory.path()).unwrap();
    fs::write(home.join("not-executable"), b"secret not executable\n").unwrap();
    for (cwd, command, code) in [
        (home.clone(), home.join("missing-command"), 127),
        (home.clone(), home.join("not-executable"), 126),
        (home.join("missing-cwd"), home.join("missing-command"), 126),
    ] {
        let path = home.join("exec.sock");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_climon2-daemon"))
            .arg("--exec-command")
            .arg(&path)
            .arg("keep-shell")
            .arg(&cwd)
            .arg(&command)
            .spawn()
            .unwrap();
        // The helper connects before it execs. Its end is read before each
        // accept, so a connection it made before ending is still accepted.
        let mut stream = give_up::wait_for("the helper's connection", || {
            let ended = child.try_wait().unwrap().is_some();
            match listener.accept() {
                Ok((stream, _)) => Some(stream),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    assert!(!ended, "helper ended without connecting");
                    None
                }
                Err(error) => panic!("{error}"),
            }
        });
        stream.set_nonblocking(false).unwrap();
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).unwrap();
        assert_eq!(reply, [0, code]);
        assert_eq!(child.wait().unwrap().code(), Some(i32::from(code)));
        fs::remove_file(&path).unwrap();
    }
}

/// #25: unsupervised, a controlled pre-readiness panic sends no readiness reply, creates no
/// session files and ends the daemon by itself with the sanitized diagnostic logged.
#[cfg(feature = "test-hooks")]
#[test]
fn unsupervised_controlled_panic_ends_the_daemon_without_readiness() {
    let (prepared, readiness, status) = unsupervised(
        "exit",
        |command, _| {
            command.env("CLIMON2_DAEMON_FAULT", "panic");
        },
        false,
    );
    assert!(readiness.is_empty());
    assert_eq!(status.code(), Some(101));
    let log = fs::read_to_string(prepared.home.join(format!("logs/{ID}/daemon.log"))).unwrap();
    assert!(log.contains("climon2: daemon panic"));
    assert!(!log.contains("controlled daemon fault"));
    assert_startup_files_removed(&prepared);
}

/// #25/#19: faults are named, hook-only, bounded by the production readiness deadline.
/// A never-ready daemon ends when the launcher's own readiness deadline passes,
/// as its timed-out wait shows; a panic ends it before that, as a closed pipe.
/// The never-ready daemon's starter reads its five seconds on the start-up clock,
/// standing still, which the test moves to them once the daemon has started
/// logging: after the starter set its deadline. That they are exact, 1 ms short
/// and at them, is proven on the same pace in `climon2-platform`'s
/// `daemon.hook.rs`, and the CLI's own five seconds in its `exec` tests (#19).
#[cfg(feature = "test-hooks")]
#[test]
fn controlled_panic_is_captured_and_never_ready_ends_at_the_readiness_deadline() {
    for fault in ["panic", "never-ready"] {
        let mut mover = None;
        let (session, readiness) = Session::attempt(
            "exit",
            |command, home| {
                command.env("CLIMON2_DAEMON_FAULT", fault);
                if fault == "never-ready" {
                    let clock = StillClock::stopped(home.join("startup-clock"));
                    command.env(daemon::STARTUP_CLOCK, clock.file());
                    let log = home.join(format!("logs/{ID}/daemon.log"));
                    mover = Some(thread::spawn(move || {
                        give_up::wait_for("the daemon's log", || log.exists().then_some(()));
                        clock.set(5_000);
                    }));
                }
            },
            false,
            false,
        );
        if let Some(mover) = mover {
            mover.join().unwrap();
        }
        let timed_out = readiness.unwrap_err().kind() == io::ErrorKind::TimedOut;
        assert_eq!(timed_out, fault == "never-ready", "{fault}");
        if fault == "panic" {
            let log = fs::read_to_string(
                session
                    .directory
                    .path()
                    .join(format!("logs/{ID}/daemon.log")),
            )
            .unwrap();
            assert!(log.contains("climon2: daemon panic"));
            assert!(!log.contains("controlled daemon fault"));
        }
        assert!(!session.metadata.exists());
        assert!(!session.socket.exists());
        assert!(!session.startup_socket.exists());
        assert!(!session.directory.path().join("fixture-pid").exists());
    }
}

/// A HUP-ignoring job of the job-control shell. `daemonize` instead starts an `outsider` in a
/// new session (as setsid/daemonizing tools do) and exits.
fn job_fixture(job: &str) -> ! {
    if job == "daemonize" {
        use std::os::unix::process::CommandExt;
        let mut outsider = Command::new(std::env::current_exe().unwrap());
        outsider
            .args(FIXTURE_ARGS)
            .env("DAEMON_FIXTURE_MODE", "job-outsider")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        unsafe {
            outsider.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        process::unix::before_fork();
        outsider.spawn().unwrap();
        std::process::exit(0);
    }
    unsafe {
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
    }
    fs::write(format!("job-{job}-pid"), std::process::id().to_string()).unwrap();
    fs::write(format!("job-{job}-ready"), b"").unwrap();
    lives_on();
}

/// A fixture with this variable checks its size only once its session lets
/// it ([`Session::size_checked`]), as late as a loaded host may start it
/// (#1842): a test that resized before the session's own wait would hang.
const HELD: &str = "DAEMON_FIXTURE_HELD";

static WINCHES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// `COLSxROWS`, followed by any pixel size: clients send none, so none may be reported.
fn terminal_size() -> String {
    let mut size = std::mem::MaybeUninit::<libc::winsize>::uninit();
    assert_eq!(
        unsafe { libc::ioctl(0, libc::TIOCGWINSZ, size.as_mut_ptr()) },
        0
    );
    let size = unsafe { size.assume_init() };
    let pixels = match (size.ws_xpixel, size.ws_ypixel) {
        (0, 0) => String::new(),
        (width, height) => format!(" {width}x{height}px"),
    };
    format!("{}x{}{pixels}", size.ws_col, size.ws_row)
}

/// Records each line it reads with the terminal size at that moment.
fn record_lines() -> ! {
    for line in io::stdin().lines() {
        let line = line.unwrap();
        if line == "end" {
            std::process::exit(0);
        }
        let mut lines = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("lines")
            .unwrap();
        writeln!(lines, "{line} {}", terminal_size()).unwrap();
    }
    std::process::exit(1);
}

/// Floods the terminal while the fixture's other thread goes on reading its
/// input (#2114): once the test writes `flood-<n>`, `n` counting from 1,
/// prints as many MiB of `x` as the file says, setting the title
/// `flood-<n>-<i>` after each, `i` counting from 1, and `fixture-ready`
/// again, then creates `flooded-<n>`.
fn flood_when_asked() {
    thread::spawn(|| {
        for flood in 1.. {
            let asked = format!("flood-{flood}");
            wait_file(Path::new(&asked));
            let mib: usize = fs::read_to_string(&asked).unwrap().parse().unwrap();
            let bytes = vec![b'x'; 1024 * 1024];
            for written in 1..=mib {
                io::stdout().write_all(&bytes).unwrap();
                print!("\x1b]2;flood-{flood}-{written}\x07");
            }
            println!("\nfixture-ready");
            fs::write(format!("flooded-{flood}"), b"").unwrap();
        }
    });
}

/// The `bytes` bytes the fixture's `copy` command copies: every byte
/// value, in a run that no chunk boundary repeats.
fn patterned(bytes: usize) -> Vec<u8> {
    (0..bytes).map(|at| (at % 251) as u8).collect()
}

/// Prints what the test appends to `script`, one command per line, and
/// acknowledges each in `acks`: `rows A B` prints numbered rows, `same N`
/// prints `N` identical rows and `clear` erases the scrollback. Title commands
/// set the window title: `title TEXT`, `title-empty`, `title-bytes N` (N
/// UTF-8 bytes, `é` repeated), `titles A B` (`t-A` through `t-B` in one
/// write) and `long-titles A B` (the same, each padded with `x` to 4,000
/// bytes); `text TEXT` prints TEXT as a line, `colors N` prints `N` rows
/// whose every cell changes colour, `print TEXT` prints TEXT with each `\e`
/// replaced by ESC and no line end, `copy N` writes the `N` bytes of
/// [`patterned`] to the clipboard with OSC 52, `reset` is `ESC c`, and
/// `exit` ends the fixture with status 0, `exit N` with status `N` and
/// `signal N` by signal `N`.
fn follow_script() -> ! {
    print!("fixture-ready\r\n");
    io::stdout().flush().unwrap();
    let mut done = 0;
    loop {
        let script = give_up::wait_for("the test's next script command", || {
            let script = fs::read_to_string("script").unwrap_or_default();
            (script.lines().count() > done).then_some(script)
        });
        let commands: Vec<&str> = script.lines().collect();
        for command in &commands[done..] {
            let words: Vec<&str> = command.split(' ').collect();
            let mut out = io::stdout().lock();
            match words[..] {
                ["rows", first, last] => {
                    for row in first.parse::<u32>().unwrap()..=last.parse().unwrap() {
                        write!(out, "row-{row:04}\r\n").unwrap();
                    }
                }
                ["same", rows] => {
                    for _ in 0..rows.parse().unwrap() {
                        write!(out, "same\r\n").unwrap();
                    }
                }
                ["clear"] => write!(out, "\x1b[3J").unwrap(),
                ["sync"] => write!(out, "\x1b[?2026h").unwrap(),
                ["exit"] => std::process::exit(0),
                ["exit", code] => std::process::exit(code.parse().unwrap()),
                ["signal", number] => {
                    unsafe { libc::raise(number.parse().unwrap()) };
                    unreachable!("signal {number} did not end the fixture");
                }
                ["reset"] => write!(out, "\x1bc").unwrap(),
                ["title-empty"] => write!(out, "\x1b]2;\x07").unwrap(),
                ["title-bytes", bytes] => {
                    let bytes: usize = bytes.parse().unwrap();
                    let title = "é".repeat(bytes / 2) + &"x".repeat(bytes % 2);
                    write!(out, "\x1b]2;{title}\x07").unwrap();
                }
                ["titles", first, last] => {
                    for title in first.parse::<u32>().unwrap()..=last.parse().unwrap() {
                        write!(out, "\x1b]2;t-{title}\x07").unwrap();
                    }
                }
                ["long-titles", first, last] => {
                    for title in first.parse::<u32>().unwrap()..=last.parse().unwrap() {
                        let head = format!("t-{title}-");
                        let padding = "x".repeat(4000 - head.len());
                        write!(out, "\x1b]2;{head}{padding}\x07").unwrap();
                    }
                }
                ["title", ..] => write!(out, "\x1b]2;{}\x07", &command["title ".len()..]).unwrap(),
                ["text", ..] => write!(out, "{}\r\n", &command["text ".len()..]).unwrap(),
                ["print", ..] => {
                    let text = command["print ".len()..].replace("\\e", "\x1b");
                    write!(out, "{text}").unwrap();
                }
                ["copy", bytes] => {
                    let copy = patterned(bytes.parse().unwrap());
                    let base64 = base64::engine::general_purpose::STANDARD;
                    let encoded = base64::Engine::encode(&base64, copy);
                    write!(out, "\x1b]52;c;{encoded}\x1b\\").unwrap();
                }
                ["colors", rows] => {
                    for _ in 0..rows.parse().unwrap() {
                        for cell in 0..90 {
                            write!(out, "\x1b[{}mc", 31 + cell % 7).unwrap();
                        }
                        write!(out, "\x1b[0m\r\n").unwrap();
                    }
                }
                _ => panic!("unknown script command {command:?}"),
            }
            out.flush().unwrap();
            let mut acks = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("acks")
                .unwrap();
            writeln!(acks, "{command}").unwrap();
        }
        done = commands.len();
    }
}

/// A raw bracketed-paste application recording every byte it reads until
/// `END`; with a `query`, it asks the terminal once its first input arrives.
fn record_input(file: &str, query: Option<&str>) -> ! {
    let mut termios = std::mem::MaybeUninit::<libc::termios>::uninit();
    assert_eq!(unsafe { libc::tcgetattr(0, termios.as_mut_ptr()) }, 0);
    let mut termios = unsafe { termios.assume_init() };
    unsafe {
        libc::cfmakeraw(&mut termios);
    }
    assert_eq!(unsafe { libc::tcsetattr(0, libc::TCSANOW, &termios) }, 0);
    print!("\x1b[?2004hfixture-ready");
    io::stdout().flush().unwrap();
    let mut pasted = Vec::new();
    let mut buffer = [0; 4096];
    while !pasted.ends_with(b"END") {
        let count = io::stdin().read(&mut buffer).unwrap();
        assert_ne!(count, 0);
        if pasted.is_empty()
            && let Some(query) = query
        {
            print!("{query}");
            io::stdout().flush().unwrap();
        }
        pasted.extend_from_slice(&buffer[..count]);
        fs::write(file, &pasted).unwrap();
    }
    std::process::exit(0);
}

/// Counts the SIGWINCHes its terminal raises until a line arrives, then
/// writes `resized` as the count and the size, `1 102x30` for one resize to
/// 102x30.
///
/// libtest runs this fixture on a thread of its own, and the kernel hands a
/// process's SIGWINCH to its main thread, which libtest keeps waiting for
/// the result. That handler can run after the line is read, so a terminal
/// whose size differs from `started` waits for its first SIGWINCH to be
/// counted: the resize raised it before the line could be written.
fn count_winches(started: &str) -> ! {
    extern "C" fn counted(_: libc::c_int) {
        WINCHES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    unsafe {
        libc::signal(
            libc::SIGWINCH,
            counted as extern "C" fn(libc::c_int) as libc::sighandler_t,
        );
    }
    print!("fixture-ready");
    io::stdout().flush().unwrap();
    let mut line = String::new();
    io::stdin().read_line(&mut line).unwrap();
    let size = terminal_size();
    while size != started && WINCHES.load(std::sync::atomic::Ordering::SeqCst) == 0 {
        thread::yield_now();
    }
    let winches = WINCHES.load(std::sync::atomic::Ordering::SeqCst);
    fs::write("resized", format!("{winches} {size}")).unwrap();
    std::process::exit(0);
}

/// Closes every descriptor of its terminal, so the daemon reads the end of
/// its output, and keeps running: `terminal-closed` says it closed them.
/// It exits with status 3 once `finish` appears, or after 45 seconds.
fn close_terminal() -> ! {
    for descriptor in 0..3 {
        unsafe { libc::close(descriptor) };
    }
    fs::write("terminal-closed", b"").unwrap();
    climon2_test_term::give_up::poll_for(|| Path::new("finish").exists().then_some(()));
    std::process::exit(3);
}

/// A raw application recording every byte it reads in `focused` until
/// `END`. Input ending in `ON` or `OFF` turns focus reporting (mode 1004) on
/// or off, acknowledged by printing `focus-on` or `focus-off`.
fn record_focus() -> ! {
    let mut termios = std::mem::MaybeUninit::<libc::termios>::uninit();
    assert_eq!(unsafe { libc::tcgetattr(0, termios.as_mut_ptr()) }, 0);
    let mut termios = unsafe { termios.assume_init() };
    unsafe {
        libc::cfmakeraw(&mut termios);
    }
    assert_eq!(unsafe { libc::tcsetattr(0, libc::TCSANOW, &termios) }, 0);
    print!("fixture-ready");
    io::stdout().flush().unwrap();
    let mut received = Vec::new();
    let mut buffer = [0; 4096];
    while !received.ends_with(b"END") {
        let count = io::stdin().read(&mut buffer).unwrap();
        assert_ne!(count, 0);
        received.extend_from_slice(&buffer[..count]);
        fs::write("focused", &received).unwrap();
        if received.ends_with(b"ON") {
            print!("\x1b[?1004hfocus-on");
        } else if received.ends_with(b"OFF") {
            print!("\x1b[?1004lfocus-off");
        }
        io::stdout().flush().unwrap();
    }
    std::process::exit(0);
}

/// Records this fixture's process ID under `name` all at once, so a test that sees
/// the file never reads it empty or half-written (#1064).
fn write_pid(name: &str) {
    let temporary = format!("{name}.tmp");
    fs::write(&temporary, std::process::id().to_string()).unwrap();
    fs::rename(&temporary, name).unwrap();
}

#[test]
#[ignore = "owned generic terminal fixture subprocess"]
fn fixture_child() {
    let mode = std::env::var("DAEMON_FIXTURE_MODE").unwrap();
    // A test that dies before it ends its session leaves no fixture running
    // for ever: each ends itself once give-up code gives up.
    let _life = give_up::watch(|| std::process::exit(0));
    if let Some(job) = mode.strip_prefix("job-") {
        job_fixture(job);
    }
    if mode.starts_with("holder-") {
        write_pid("descendant-pid");
        unsafe {
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
        }
        if mode == "holder-released" {
            release_terminal();
        }
        fs::write("descendant-ready", b"").unwrap();
        if mode == "holder-cap" {
            loop {
                if io::stdout().write_all(&vec![b'z'; 32768]).is_err() {
                    std::process::exit(0);
                }
            }
        }
        lives_on();
    }
    write_pid("fixture-pid");
    if std::env::var_os(HELD).is_some() {
        wait_file(Path::new("size-check"));
    }
    let size = terminal_size();
    if mode == "zero-size" {
        // Publish atomically: the test polls for the name, then reads the contents.
        fs::write("initial-size.tmp", &size).unwrap();
        fs::rename("initial-size.tmp", "initial-size").unwrap();
    } else {
        assert_eq!(size, "91x37");
        // A client that attaches from a host of another size changes the terminal's:
        // it waits for this first ([`Session::size_checked`]).
        fs::write("size-checked", b"").unwrap();
    }
    if mode == "raw" {
        let mut termios = std::mem::MaybeUninit::<libc::termios>::uninit();
        assert_eq!(unsafe { libc::tcgetattr(0, termios.as_mut_ptr()) }, 0);
        let mut termios = unsafe { termios.assume_init() };
        unsafe {
            libc::cfmakeraw(&mut termios);
        }
        assert_eq!(unsafe { libc::tcsetattr(0, libc::TCSANOW, &termios) }, 0);
    }
    if mode == "ignore-hup" {
        unsafe {
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
        }
        // A session waits for this before its test goes on (#1574).
        fs::write("hup-ignored", b"").unwrap();
    }
    if mode == "paste" {
        print!("\x1b[?2004hfixture-ready");
        io::stdout().flush().unwrap();
        lives_on();
    }
    if mode == "sync" {
        // A begin at give-up code's sampling pace for the fixture's life,
        // and never an end.
        let mut frame = 0;
        give_up::sample_for_ever(|| {
            print!("\x1b[?2026hframe-{frame}\r");
            io::stdout().flush().unwrap();
            if frame == 0 {
                fs::write("sync-ready", b"").unwrap();
            }
            frame += 1;
        });
    }
    if mode == "partial" {
        print!("\x1b[");
        io::stdout().flush().unwrap();
        fs::write("partial-ready", b"").unwrap();
        lives_on();
    }
    if mode == "history" {
        let mut out = io::stdout().lock();
        for row in 0..10_000 {
            write!(out, "history-row {row:05} {}\r\n", "h".repeat(60)).unwrap();
        }
        out.flush().unwrap();
        fs::write("history-ready", b"").unwrap();
        lives_on();
    }
    if mode == "winch" {
        count_winches(&size);
    }
    if mode == "tui-restore" {
        let mut termios = std::mem::MaybeUninit::<libc::termios>::uninit();
        assert_eq!(unsafe { libc::tcgetattr(0, termios.as_mut_ptr()) }, 0);
        let mut termios = unsafe { termios.assume_init() };
        unsafe {
            libc::cfmakeraw(&mut termios);
        }
        assert_eq!(unsafe { libc::tcsetattr(0, libc::TCSANOW, &termios) }, 0);
        print!(
            "\x1b[?1049h\x1b[?1000h\x1b[?2004h\x1b[?1h\
             \x1b[2J\x1b[4;5HRESTORED-DISPLAY"
        );
        io::stdout().flush().unwrap();
        fs::write("draw-count", b"1").unwrap();
        fs::write("tui-ready", b"").unwrap();
        let mut byte = [0];
        io::stdin().read_exact(&mut byte).unwrap();
        fs::write("input-accepted", byte).unwrap();
        print!("INPUT-ACCEPTED");
        std::process::exit(42);
    }
    if mode == "paste-record" {
        record_input("pasted", None);
    }
    if mode == "reply-record" {
        record_input("recorded", Some("\x1b[c"));
    }
    if mode == "status-query-record" {
        record_input("recorded", Some("\x1b]7501;?\x1b\\\x1b[c"));
    }
    if mode == "focus-record" {
        record_focus();
    }
    if mode.starts_with("retain-") || mode == "script" {
        follow_script();
    }
    print!("fixture-ready");
    io::stdout().flush().unwrap();
    if mode == "lines" {
        record_lines();
    }
    if mode == "behind" {
        flood_when_asked();
        record_lines();
    }
    if mode == "ignore-hup" {
        output_when_asked();
    }
    if mode == "close-terminal" {
        close_terminal();
    }
    if mode.starts_with("drain-") {
        let mut line = String::new();
        io::stdin().read_line(&mut line).unwrap();
        let _child = Command::new(std::env::current_exe().unwrap())
            .args(FIXTURE_ARGS)
            .env(
                "DAEMON_FIXTURE_MODE",
                match mode.as_str() {
                    "drain-cap" => "holder-cap",
                    "drain-released" => "holder-released",
                    _ => "holder-idle",
                },
            )
            .spawn()
            .unwrap();
        climon2_test_term::give_up::until(|gave_up| {
            if Path::new("descendant-ready").exists() {
                return Some(());
            }
            assert!(!gave_up);
            None
        });
        print!("leader-final");
        io::stdout().flush().unwrap();
        std::process::exit(23);
    }
    if mode == "raw" {
        let mut payload = vec![0; 65535];
        io::stdin().read_exact(&mut payload).unwrap();
        io::stdout().write_all(&payload).unwrap();
        std::process::exit(0);
    }
    if mode == "zero-size" {
        let mut line = String::new();
        io::stdin().read_line(&mut line).unwrap();
        fs::write("resized", terminal_size()).unwrap();
        std::process::exit(0);
    }
    if mode == "early" || mode == "early-after-restore" {
        if mode == "early-after-restore" {
            wait_file(Path::new("finish-early"));
        }
        print!("early-final");
        std::process::exit(43);
    }
    if mode == "exit" || mode == "signal" || mode == "long-paths" {
        let mut line = String::new();
        io::stdin().read_line(&mut line).unwrap();
        if mode == "signal" {
            unsafe {
                libc::raise(libc::SIGTERM);
            }
        }
        print!("final-bytes");
        std::process::exit(42);
    }
    if mode == "flood" {
        let mut line = String::new();
        io::stdin().read_line(&mut line).unwrap();
        wait_file(Path::new("flood-released"));
        let bytes = vec![b'x'; 32768];
        for chunk in 0..256 {
            if chunk == 255 {
                give_up::wait_for("the probe's answer", || {
                    Path::new("probed").exists().then_some(())
                });
            }
            io::stdout().write_all(&bytes).unwrap();
        }
        std::process::exit(17);
    }
    lives_on();
}

/// Once the test asks for it with the file `output-asked`, prints at give-up
/// code's sampling pace for as long as the terminal is open: each output
/// starts a turn of a session loop whose ticks are held (#1872). The
/// session's hang-up closes the terminal, and the fixture then lives on.
fn output_when_asked() {
    if give_up::poll_for(|| Path::new("output-asked").exists().then_some(())).is_none() {
        return;
    }
    give_up::sample_for_ever(|| {
        let mut out = io::stdout();
        if out.write_all(b".").and_then(|()| out.flush()).is_err() {
            lives_on();
        }
    });
}

/// Closes this process's every handle on the terminal, as macOS's revoke
/// takes a descendant's when the session leader exits.
fn release_terminal() {
    for descriptor in 0..3 {
        unsafe { libc::close(descriptor) };
    }
}

/// Keeps the fixture running until its session ends it, or its life does
/// ([`fixture_child`]).
fn lives_on() -> ! {
    loop {
        thread::park();
    }
}

/// #158: a failed wait's timestamps read as daemon.log's, so the two line up.
#[test]
fn readiness_wait_evidence_is_in_daemon_log_time() {
    // 2026-11-15T12:21:12.197123Z, the daemon start in #158's first evidence.
    let time = UNIX_EPOCH + Duration::from_micros(1_794_745_272_197_123);
    assert_eq!(utc(time), "2026-11-15T12:21:12.197123Z");
    assert_eq!(utc(UNIX_EPOCH), "1970-01-01T00:00:00.000000Z");
    assert_eq!(
        utc(UNIX_EPOCH + Duration::from_secs(951_782_400)),
        "2000-02-29T00:00:00.000000Z"
    );
}
