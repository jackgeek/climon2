//! A quiet session's daemon at rest on Windows (#1926, #1921), the form there
//! of `climon2-daemon`'s `tests/revision1/idle.rs`: it takes a turn only when
//! something happens, output, a client, the command's end or its next
//! deadline, never a tick at a time, and a command that left its console and
//! goes on costs no more than one that prints nothing. With the same clocks,
//! the end of such a session: a client that has not read it yet still gets
//! the command's result (#2224).
//!
//! Both of the daemon's clocks stand still, and the tests wake it each time
//! they move them (`CLIMON2_DAEMON_CLOCK`'s `.wake` socket), so its turns are
//! counted exactly and nothing but the test ends its sleep. A release archive
//! has no such clock, so there is nothing to check on one.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_core::{
    protocol::{HelloReply, HelloRequest, read_frame, write_frame},
    wire::{
        self, Acquire, CommandResult, ControlRecord, Counter, Families, FrameLimit, Mode, Open,
        ServerMessage,
    },
};
use climon2_platform::runtime::SocketStream;
use climon2_test_term::{fixture_args, give_up, hook_clock::StillClock, rerun_outside};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};
use support::{Home, Package, processes};
use windows_sys::Win32::System::Console::FreeConsole;

climon2_test_term::outside_relay!();

/// Whether the binaries under test are a release archive's, which have no
/// test hooks.
fn archive() -> bool {
    env::var_os("CLIMON2_E2E_ARCHIVE").is_some()
}

/// The variable that makes this test program a session's command: the folder
/// it meets the test in.
const MEETING: &str = "CLIMON2_IDLE_MEETING";
/// Set as well when the command leaves its console.
const LEAVES: &str = "CLIMON2_IDLE_LEAVES";
/// The status the command ends with.
const STATUS: u32 = 7;
/// The title the command sets with the last bytes it ever prints.
const TITLE: &str = "climon2 is quiet";

/// The session's command: it sets its title, prints nothing from then on,
/// leaves its console if it is asked to, and goes on until the test has it
/// end.
#[test]
#[ignore = "owned subprocess fixture"]
fn quiet_command() {
    let Some(meeting) = env::var_os(MEETING).map(PathBuf::from) else {
        return;
    };
    print!("\x1b]0;{TITLE}\x07");
    std::io::stdout().flush().unwrap();
    if env::var_os(LEAVES).is_some() {
        give_up::wait_for("the test to have it leave", || {
            meeting.join("leave").exists().then_some(())
        });
        // Leaving a console takes no pointers.
        assert_ne!(unsafe { FreeConsole() }, 0);
    }
    give_up::wait_for("the test to have it end", || {
        meeting.join("end").exists().then_some(())
    });
    std::process::exit(STATUS as i32);
}

/// The status clock's first reading, in milliseconds since the Unix epoch.
const T0: u64 = 1_800_000_000_000;

/// A detached session of [`quiet_command`] on two clocks standing still.
struct Quiet {
    home: Home,
    package: Package,
    timers: StillClock,
}

impl Quiet {
    fn start(leaves: bool) -> Self {
        let (package, home) = (Package::new(), Home::new());
        let meeting = home.0.path().to_owned();
        let timers = StillClock::stopped(meeting.join("timers"));
        fs::write(meeting.join("clock"), T0.to_string()).unwrap();
        let mut exec = Command::new(package.launcher());
        climon2_test_term::process_outside_any_session(&mut exec)
            .args(["exec", "--detached", "--"])
            .arg(env::current_exe().unwrap())
            .args(fixture_args("quiet_command"))
            .env("CLIMON2_HOME", home.home())
            .env("LOCALAPPDATA", home.local())
            .env("CLIMON2_DAEMON_CLOCK", meeting.join("clock"))
            .env("CLIMON2_DAEMON_TIMERS_CLOCK", timers.file())
            .env(MEETING, &meeting);
        if leaves {
            exec.env(LEAVES, "1");
        }
        let started = exec.output().unwrap();
        assert!(started.status.success(), "{started:?}\n{}", home.logs());
        Self {
            home,
            package,
            timers,
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.home.0.path().join(name)
    }

    /// Has the command do `what`.
    fn tell(&self, what: &str) {
        fs::write(self.file(what), b"").unwrap();
    }

    /// A client that said hello and was answered.
    fn client(&self) -> SocketStream {
        let [session] = self.home.sessions().try_into().unwrap();
        let mut stream = SocketStream::connect(session.socket_path.as_str()).unwrap();
        give_up::limit_socket_reads(&stream);
        let hello = HelloRequest { protocol: 1 }.to_frame().unwrap();
        write_frame(&mut stream, &hello).unwrap();
        HelloReply::from_frame(&read_frame(&mut stream).unwrap()).unwrap();
        stream
    }

    /// A passive monitor connection, once the command's title reached it:
    /// the daemon then read everything the command ever prints.
    fn watcher(&self) -> SocketStream {
        let mut stream = self.client();
        let title = Families::new(vec!["title-v1".to_owned()]).unwrap();
        let none = Families::new(Vec::new()).unwrap();
        let open = Open {
            request_id: Counter::new(1).unwrap(),
            revision: 1,
            capabilities: wire::Requested::new(title, none).unwrap(),
            mode: Mode::Monitor,
        };
        wire::write_frame(&mut stream, &open.to_frame(), limit()).unwrap();
        loop {
            let title = match message(&mut stream) {
                ServerMessage::InitialMetadata(metadata) => match metadata.title() {
                    wire::Available::Available(title) => title.clone(),
                    unavailable => panic!("no title: {unavailable:?}"),
                },
                ServerMessage::TitleChanged(changed) => changed.title,
                ServerMessage::Response(_) => None,
                other => panic!("neither a title nor an answer: {other:?}"),
            };
            if title.is_some_and(|title| title.contains(TITLE)) {
                return stream;
            }
        }
    }

    /// Moves both clocks to `millis` past their start, wakes the daemon and
    /// waits until a turn that read them has ended.
    fn advance(&self, millis: u64) {
        self.timers.set(millis);
        let (clock, now) = (self.file("clock"), (T0 + millis).to_string());
        replace(&clock, &now);
        SocketStream::connect(clock.with_extension("wake")).unwrap();
        let acknowledged = clock.with_extension("ack");
        give_up::wait_for("a turn that read the clock", || {
            let read = fs::read_to_string(&acknowledged).unwrap_or_default();
            (read == now).then_some(())
        });
    }

    /// The turns the daemon had started when it acknowledged the clock's
    /// last value, and the sleeps it had taken with nothing under way.
    fn turns(&self) -> (u64, u64) {
        let counts = fs::read_to_string(self.file("clock.turns")).unwrap();
        let (turns, sleeps) = counts.split_once(' ').unwrap();
        (turns.parse().unwrap(), sleeps.parse().unwrap())
    }

    /// Moves the clocks a minute on in 250 ms steps, past dozens of job looks
    /// and status samples: each step costs exactly the one turn that read it,
    /// and each turn ends in a sleep with nothing under way, which only the
    /// next step ends. `late` is how many turns besides may still come from
    /// what happened before. A daemon that ticks can keep pace with the steps
    /// alone, so before every tenth another program starts and ends, which
    /// outlasts a tick and changes nothing for one that sleeps.
    fn sleeps_through_a_minute(&self, late: u64) {
        self.advance(1);
        self.advance(2);
        let (turned, slept) = self.turns();
        for step in 1..=240 {
            if step % 10 == 0 {
                self.another_program();
            }
            self.advance(2 + step * 250);
            let (turns, sleeps) = self.turns();
            let besides = (turns - turned - step, sleeps - slept - step);
            assert!(
                besides.0 <= late && besides.0 == besides.1,
                "turns and sleeps besides one for each step, by step {step}: {besides:?}"
            );
        }
    }

    /// Runs a program that has nothing to do with the session.
    fn another_program(&self) {
        let version = Command::new(self.package.launcher())
            .arg("--version")
            .env("CLIMON2_HOME", self.home.home())
            .env("LOCALAPPDATA", self.home.local())
            .output()
            .unwrap();
        assert!(version.status.success(), "{version:?}");
    }

    /// Ends the command. The daemon hears of it though its clocks stand
    /// still, and ends the session with the command's status in its log.
    fn ends(&self) {
        // The drain and the final flush run on the timers clock.
        self.ends_at(3_600_000);
    }

    /// As [`ends`](Self::ends), with the timers clock moved to `millis` once
    /// the daemon heard of the command's end.
    fn ends_at(&self, millis: u64) {
        self.tell("end");
        let line = format!("status=\"{STATUS:#010x}\"");
        let heard = give_up::poll_for(|| self.home.logs().contains(&line).then_some(()));
        assert!(heard.is_some(), "no {line}:\n{}", self.home.logs());
        self.timers.set(millis);
        give_up::poll_for(|| self.home.sessions().is_empty().then_some(()));
        assert!(self.home.sessions().is_empty(), "{}", self.home.logs());
    }
}

fn limit() -> FrameLimit {
    FrameLimit::new(1_048_576).unwrap()
}

fn message(stream: &mut SocketStream) -> ServerMessage {
    let frame = wire::read_frame(stream, limit()).unwrap();
    ServerMessage::from_frame(&frame.expect("a frame before the connection closed")).unwrap()
}

/// Gives `file` the content `text`, whole. A rename fails while the daemon
/// reads the file, and is tried again.
fn replace(file: &Path, text: &str) {
    let written = file.with_extension("new-clock");
    fs::write(&written, text).unwrap();
    give_up::wait_for("the clock's file to be replaced", || {
        fs::rename(&written, file).ok()
    });
}

/// #1926: a session that prints nothing, watched by a passive monitor
/// connection. It still answers a new client at once, though nothing but that
/// client can wake it.
#[test]
fn a_quiet_sessions_daemon_takes_one_turn_per_clock_step_and_none_between() {
    if archive() || rerun_outside() {
        return;
    }
    let quiet = Quiet::start(false);
    let watcher = quiet.watcher();
    quiet.sleeps_through_a_minute(0);
    drop(quiet.client());
    drop(watcher);
    quiet.ends();
}

/// #1921: the command leaves its console, which then has no process left, so
/// its output has ended, and goes on. The end itself may cost one turn,
/// whenever the daemon hears of it. The command's own end is still noticed.
#[test]
fn a_command_that_left_its_console_leaves_its_daemon_asleep_until_it_ends() {
    if archive() || rerun_outside() {
        return;
    }
    let quiet = Quiet::start(true);
    let watcher = quiet.watcher();
    let hosts = || processes::named(&quiet.package.version(), "OpenConsole.exe");
    assert_eq!(hosts().len(), 1);
    quiet.tell("leave");
    give_up::wait_for("the console to go", || hosts().is_empty().then_some(()));
    quiet.sleeps_through_a_minute(1);
    drop(watcher);
    quiet.ends();
}

/// #2224: a client that sends a request once the session is over, and only
/// then reads, still learns the command's result, and then reads the end of
/// the connection. Windows discards what a client had not read once it
/// writes to a connection the daemon closed, so the daemon closes it only
/// after the client did. The timers clock moves far enough to end the drain
/// of the command's output, and stands 1 ms short of the second the daemon
/// then waits at most, whenever that began. This is the order in which
/// `c2 exec` lost the status of a command that ended just as its client
/// became ready. Once the client closed its end, the daemon ends.
#[test]
fn a_client_that_writes_after_the_sessions_end_still_reads_the_commands_result() {
    if archive() || rerun_outside() {
        return;
    }
    let quiet = Quiet::start(false);
    let mut watcher = quiet.watcher();
    quiet.ends_at(999);
    let late = Acquire {
        request_id: Counter::new(2).unwrap(),
    };
    wire::write_frame(&mut watcher, &late.to_frame(), limit()).unwrap();
    let result = loop {
        if let ServerMessage::CommandFinal(end) = message(&mut watcher) {
            break end.command_result().clone();
        }
    };
    assert_eq!(result, CommandResult::Exit { code: STATUS });
    assert!(wire::read_frame(&mut watcher, limit()).unwrap().is_none());
    let daemons = || processes::named(&quiet.package.version(), "climon2-daemon.exe");
    assert_eq!(daemons().len(), 1, "the daemon waits for its client");
    drop(watcher);
    give_up::wait_for("the daemon to end", || daemons().is_empty().then_some(()));
}
