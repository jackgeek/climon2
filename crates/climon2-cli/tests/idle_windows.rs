//! A quiet session's daemon at rest on Windows (#1926, #1921), the form there
//! of `climon2-daemon`'s `tests/revision1/idle.rs`: it takes a turn only when
//! something happens, output, a client, the command's end or its next
//! deadline, never a tick at a time, and a command that left its console and
//! goes on costs no more than one that prints nothing. With the same clocks,
//! the end of such a session: a client that has not read it yet still gets
//! the command's result (#2224). And the end of one connection: its client
//! still gets the last record it was sent, and holds it only so long (#2229),
//! also when it is far behind as the session ends (#2136).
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
        self, Acquire, AuthorityIds, CommandResult, ControlRecord, Counter, Families, FrameLimit,
        Geometry, Leave, Mode, Open, Outcome, Ready, ServerMessage, Success,
    },
};
use climon2_platform::runtime::SocketStream;
use climon2_test_term::{fixture_args, give_up, hook_clock::StillClock, rerun_outside};
use std::{
    env, fs,
    io::Write,
    net::Shutdown,
    num::NonZeroU32,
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
/// Holds how many MiB the command prints as it ends, if any.
const FLOOD: &str = "flood";
const MIB: usize = 1 << 20;

/// The session's command: it sets its title, prints nothing from then on,
/// leaves its console if it is asked to, and goes on until the test has it
/// end, which it may ask to come with a flood of output ([`FLOOD`]).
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
    let mib = fs::read_to_string(meeting.join(FLOOD)).map_or(0, |mib| mib.parse().unwrap());
    let line = [&[b'x'; 78][..], b"\r\n"].concat();
    let mut out = std::io::stdout();
    for _ in 0..mib * MIB / line.len() {
        out.write_all(&line).unwrap();
    }
    out.flush().unwrap();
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

    /// A client that took control of the session and was sent its whole
    /// restoration, which it has yet to confirm, and its authority.
    fn controller(&self) -> (SocketStream, AuthorityIds) {
        let mut stream = self.client();
        let size = |cells| NonZeroU32::new(cells).unwrap();
        let geometry = Geometry {
            cols: size(80),
            rows: size(24),
        };
        let interactive = open(1, Mode::Interactive(geometry));
        wire::write_frame(&mut stream, &interactive, limit()).unwrap();
        loop {
            if let ServerMessage::RestorationComplete(complete) = message(&mut stream) {
                return (stream, complete.authority);
            }
        }
    }

    /// Moves the timers clock to `millis`, and waits until the ended
    /// session's daemon has looked at it and goes on flushing.
    fn flushes_at(&self, millis: u64) {
        self.timers.set(millis);
        let line = format!("final flush kept at {millis} ms on a clock standing still");
        give_up::wait_for(&line, || self.home.logs().contains(&line).then_some(()));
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

    /// Wakes the daemon for the first time, and waits until it sleeps after
    /// that: from then on it reads the clock only when woken, so each step
    /// costs one turn (#2654).
    fn rested(&self) {
        SocketStream::connect(self.file("clock.wake")).unwrap();
        self.turns();
    }

    /// Waits until the daemon, woken before, sleeps with nothing under way at
    /// the clock's last value; and the turns it had started then, and such
    /// sleeps it had taken, this one too. No clock moved from then on
    /// shortens that sleep, so a test moves one only then (#2654).
    fn turns(&self) -> (u64, u64) {
        let now = fs::read_to_string(self.file("clock")).unwrap();
        give_up::wait_for(&format!("the daemon to sleep at {now}"), || {
            let slept = fs::read_to_string(self.file("clock.slept")).ok()?;
            // A line still being written has no end yet.
            let counts = slept.strip_suffix('\n')?.strip_prefix(&now)?;
            let (turns, sleeps) = counts.strip_prefix(' ')?.split_once(' ')?;
            Some((turns.parse().unwrap(), sleeps.parse().unwrap()))
        })
    }

    /// Moves the clocks a minute on in 250 ms steps, past dozens of job looks
    /// and status samples: each step costs exactly the one turn that read it,
    /// and each turn ends in a sleep with nothing under way, which only the
    /// next step ends. `late` is how many turns besides may still come from
    /// what happened before. A daemon that ticks can keep pace with the steps
    /// alone, so before every tenth another program starts and ends, which
    /// outlasts a tick and changes nothing for one that sleeps.
    fn sleeps_through_a_minute(&self, late: u64) {
        self.rested();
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

/// An Open with request 1 of `revision` in `mode`, selecting nothing.
fn open(revision: u32, mode: Mode) -> wire::Frame {
    let none = || Families::new(Vec::new()).unwrap();
    let open = Open {
        request_id: Counter::new(1).unwrap(),
        revision,
        capabilities: wire::Requested::new(none(), none()).unwrap(),
        mode,
    };
    open.to_frame()
}

/// An Acquire, a request whose answer nobody waits for here.
fn acquire(request_id: u64) -> wire::Frame {
    let request_id = Counter::new(request_id).unwrap();
    Acquire { request_id }.to_frame()
}

/// The code of the Fatal error that comes next, after which the stream ends.
fn fatal_code(stream: &mut SocketStream) -> String {
    let code = match message(stream) {
        ServerMessage::FatalError(wire::FatalError(error)) => {
            assert!(!error.message.is_empty());
            error.code.as_str().to_owned()
        }
        other => panic!("expected a Fatal error, got {other:?}"),
    };
    assert!(wire::read_frame(stream, limit()).unwrap().is_none());
    code
}

/// #2229: a client with more requests in flight when one of them is fatal,
/// and that sends another once the daemon is done with it, still reads the
/// Fatal error, and then the end of the stream. So does one refused its
/// first role, and one that ended its own side inside a frame. Windows
/// discards what a client had not read once it writes to a connection the
/// daemon closed, or once the daemon closes it with requests unread. Each
/// step of the clock ends a turn that began after all the client had sent.
#[test]
fn a_client_with_requests_in_flight_still_reads_why_its_connection_ended() {
    if archive() || rerun_outside() {
        return;
    }
    let quiet = Quiet::start(false);
    let mut failed = quiet.watcher();
    failed.write_all(&[0; 4]).unwrap();
    wire::write_frame(&mut failed, &acquire(2), limit()).unwrap();
    let mut refused = quiet.client();
    wire::write_frame(&mut refused, &open(2, Mode::Monitor), limit()).unwrap();
    wire::write_frame(&mut refused, &acquire(2), limit()).unwrap();
    let mut truncated = quiet.watcher();
    truncated.write_all(&[0, 0, 0, 9, 0x37]).unwrap();
    truncated.shutdown(Shutdown::Write).unwrap();
    quiet.advance(1);
    quiet.advance(2);
    for stream in [&mut failed, &mut refused] {
        // Refused where the daemon closed the connection by now.
        let _ = wire::write_frame(stream, &acquire(3), limit());
    }
    assert_eq!(fatal_code(&mut failed), "invalid_frame_length");
    match message(&mut refused) {
        ServerMessage::Response(response) => match response.outcome {
            Outcome::Rejected(rejection) => {
                assert_eq!(rejection.error.code.as_str(), "unsupported_revision");
            }
            other => panic!("the Open was served: {other:?}"),
        },
        other => panic!("expected the Open's answer, got {other:?}"),
    }
    assert!(wire::read_frame(&mut refused, limit()).unwrap().is_none());
    assert_eq!(fatal_code(&mut truncated), "truncated_frame");
    drop((failed, refused, truncated));
    quiet.ends();
}

/// #2229 (bound, on the daemon's clock): a client that never closes its end
/// after a Fatal error, and keeps sending, holds its connection for five
/// seconds and no longer. The daemon wrote the error at 1 or 2 ms, so the
/// connection is still open at 5,000 ms and closed at 5,002.
#[test]
fn a_client_that_keeps_sending_holds_a_failed_connection_for_five_seconds_at_most() {
    if archive() || rerun_outside() {
        return;
    }
    let quiet = Quiet::start(false);
    quiet.advance(1);
    let mut client = quiet.watcher();
    client.write_all(&[0; 4]).unwrap();
    quiet.advance(2);
    assert_eq!(fatal_code(&mut client), "invalid_frame_length");
    let mut send = || wire::write_frame(&mut client, &acquire(2), limit());
    for millis in [1_000, 2_500, 5_000] {
        send().unwrap();
        quiet.advance(millis);
    }
    send().expect("the connection is still open");
    quiet.advance(5_002);
    give_up::wait_for("the connection to be closed", || {
        send().is_err().then_some(())
    });
    quiet.ends();
}

/// #2229: a controller that left and keeps its connection open does not hold
/// the session: the command's end ends it, though the session's clock stands
/// still, so the five seconds the connection may stay open never pass.
#[test]
fn a_controller_that_left_and_stays_connected_does_not_hold_the_sessions_end() {
    if archive() || rerun_outside() {
        return;
    }
    let quiet = Quiet::start(false);
    let (mut client, _) = quiet.controller();
    let leave = Leave {
        request_id: Counter::new(2).unwrap(),
    };
    wire::write_frame(&mut client, &leave.to_frame(), limit()).unwrap();
    let left = loop {
        if let ServerMessage::Response(response) = message(&mut client) {
            break response.outcome;
        }
    };
    let detached = Success::Left {
        attachment_detached: true,
    };
    assert_eq!(left, Outcome::Ok(detached));
    quiet.ends();
    drop(client);
}

/// #2136 with #2224: a client that has megabytes still to read as the
/// session ends, and sends a request then, reads on for longer than the
/// second a daemon waits for a client that reads nothing. It still learns the
/// command's result, and then reads the end of the connection. The daemon
/// waits for it to close its end, and then ends. Each step reads more than
/// the socket holds, so the daemon wrote some of it at that reading of its
/// clock, and the next comes a millisecond before a second later.
#[test]
fn a_client_far_behind_as_the_session_ends_still_reads_the_commands_result() {
    if archive() || rerun_outside() {
        return;
    }
    let quiet = Quiet::start(false);
    let (mut client, authority) = quiet.controller();
    let ready = Ready {
        request_id: Counter::new(2).unwrap(),
        authority,
    };
    wire::write_frame(&mut client, &ready.to_frame(), limit()).unwrap();
    while !matches!(message(&mut client), ServerMessage::Response(_)) {}
    fs::write(quiet.file(FLOOD), "8").unwrap();
    quiet.ends_at(999);
    wire::write_frame(&mut client, &acquire(3), limit()).unwrap();
    for step in 1..=3 {
        quiet.flushes_at(step * 999);
        let mut read = 0;
        while read < 2 * MIB {
            match message(&mut client) {
                ServerMessage::Display(display) => read += display.payload.len(),
                other => panic!("expected Display, got {other:?}"),
            }
        }
    }
    let result = loop {
        if let ServerMessage::CommandFinal(end) = message(&mut client) {
            break end.command_result().clone();
        }
    };
    assert_eq!(result, CommandResult::Exit { code: STATUS });
    while wire::read_frame(&mut client, limit()).unwrap().is_some() {}
    let daemons = || processes::named(&quiet.package.version(), "climon2-daemon.exe");
    assert_eq!(daemons().len(), 1, "the daemon waits for its client");
    drop(client);
    give_up::wait_for("the daemon to end", || daemons().is_empty().then_some(()));
}
