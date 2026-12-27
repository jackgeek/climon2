//! Daemon wire revision 1 over the session socket: raw-socket peers against
//! the real daemon binary, the Contract layer of spec #73's Testing Decisions.
//! Peers encode and decode with `climon2-core`'s codec, which has its own
//! tests; expectations are written out by hand from the wire reference.
mod annotations;
mod behind;
mod clipboard;
mod ending;
mod final_flush;
mod idle;
mod interactive;
mod kept;
mod last_screen;
mod limits;
mod notifications;
mod passive;
mod signals;
mod startup;
mod status;
mod succession;
mod terminal;
mod termination;
mod yielding;

use super::{Session, terminating};
use climon2_core::wire::{
    self, Available, Cleanup, CommandFinal, CommandResult, ControlRecord, Counter, Families,
    FatalError, Frame, FrameLimit, Kill, Leave, Mode, Open, Outcome, Requested, Response,
    ServerMessage, Status, StatusChanged, StatusState, Success, Utc,
};
use climon2_test_term::give_up;
use std::{
    fs,
    io::{Read, Write},
    num::NonZeroU32,
    os::unix::net::UnixStream,
};

/// The daemon's release-constant request and server frame limit.
const FRAME_BYTES: u32 = 1_048_576;

fn limit() -> FrameLimit {
    FrameLimit::new(FRAME_BYTES).unwrap()
}

/// A peer that completed the frozen hello: its next frame selects a protocol.
fn peer(session: &Session) -> UnixStream {
    let stream = session.connect();
    give_up::limit_reads(&stream);
    stream
}

fn send(stream: &mut UnixStream, frame: &Frame) {
    wire::write_frame(stream, frame, limit()).unwrap();
}

fn request(stream: &mut UnixStream, record: &impl ControlRecord) {
    send(stream, &record.to_frame());
}

/// The next frame the daemon sent, with its exact type and body.
fn frame(stream: &mut impl Read) -> Frame {
    wire::read_frame(stream, limit())
        .unwrap()
        .expect("a frame before the daemon closed the connection")
}

fn message(stream: &mut impl Read) -> ServerMessage {
    ServerMessage::from_frame(&frame(stream)).unwrap()
}

/// The daemon closed the connection exactly between frames.
fn assert_closed(stream: &mut UnixStream) {
    assert!(wire::read_frame(stream, limit()).unwrap().is_none());
}

fn counter(value: u64) -> Counter {
    Counter::new(value).unwrap()
}

fn families(tokens: &[&str]) -> Families {
    Families::new(tokens.iter().map(|token| (*token).to_owned()).collect()).unwrap()
}

/// A standalone Kill request.
fn kill(request_id: u64, revision: u32, required: &[&str]) -> Kill {
    Kill {
        request_id: counter(request_id),
        revision,
        required_capabilities: families(required),
    }
}

fn open(request_id: u64, required: &[&str], optional: &[&str], mode: Mode) -> Open {
    Open {
        request_id: counter(request_id),
        revision: 1,
        capabilities: Requested::new(families(required), families(optional)).unwrap(),
        mode,
    }
}

/// A passive monitor connection opened with request 1: its success
/// Response, then the title its Initial metadata reports.
fn monitor(session: &Session, optional: &[&str]) -> (UnixStream, Available<Option<String>>) {
    let mut stream = peer(session);
    request(&mut stream, &open(1, &[], optional, Mode::Monitor));
    let response = message(&mut stream);
    assert!(
        matches!(
            &response,
            ServerMessage::Response(Response {
                outcome: Outcome::Ok(Success::Opened { .. }),
                ..
            })
        ),
        "{response:?}"
    );
    let ServerMessage::InitialMetadata(metadata) = message(&mut stream) else {
        panic!("no Initial metadata after the Open response");
    };
    (stream, metadata.title().clone())
}

/// The title of the next record, which must be a Title changed.
fn title_changed(stream: &mut UnixStream) -> Option<String> {
    match message(stream) {
        ServerMessage::TitleChanged(changed) => changed.title,
        other => panic!("expected Title changed, got {other:?}"),
    }
}

/// Leaves a passive registration. Its Response is the next frame, so no
/// other record was pending, and the stream then ends.
fn leave(stream: &mut UnixStream, request_id: u64) {
    request(
        stream,
        &Leave {
            request_id: counter(request_id),
        },
    );
    let left = Response {
        request_id: counter(request_id),
        outcome: Outcome::Ok(Success::Left {
            attachment_detached: false,
        }),
    };
    assert_eq!(message(stream), ServerMessage::Response(left));
    assert_closed(stream);
}

/// The next record is the rejection of `request_id` with `code`, carrying no
/// result.
fn assert_rejected(stream: &mut UnixStream, request_id: u64, code: &str) {
    assert_rejected_knowing(stream, request_id, code, None);
}

/// The next record is the rejection of `request_id` with `code`, carrying
/// `known_final`.
fn assert_rejected_knowing(
    stream: &mut UnixStream,
    request_id: u64,
    code: &str,
    known_final: Option<&CommandResult>,
) {
    let (answered, rejection) = match message(stream) {
        ServerMessage::Response(Response {
            request_id: answered,
            outcome: Outcome::Rejected(rejection),
        }) => (answered, rejection),
        other => panic!("expected a rejection of request {request_id}, got {other:?}"),
    };
    assert_eq!(answered, counter(request_id));
    assert_eq!(rejection.error.code.as_str(), code);
    assert_eq!(rejection.known_final.as_ref(), known_final);
}

fn exited(code: u32) -> CommandResult {
    CommandResult::Exit { code }
}

fn signalled(number: u32) -> CommandResult {
    let number = NonZeroU32::new(number).unwrap();
    CommandResult::Signal { number, name: None }
}

/// The Command final of `result` for a connection that did not select
/// `status-v1`: its status is null.
fn command_final(result: &CommandResult) -> ServerMessage {
    ServerMessage::CommandFinal(CommandFinal::new(result.clone(), None).unwrap())
}

/// The Command final of `result` for a connection that selected
/// `status-v1`: it carries the final status, changed at `ms` on the
/// controllable clock.
fn command_final_at(result: &CommandResult, ms: u64) -> ServerMessage {
    let final_status = status(result.final_state(), ms, None);
    ServerMessage::CommandFinal(CommandFinal::new(result.clone(), Some(final_status)).unwrap())
}

/// The controllable clock's starting reading, in milliseconds since the
/// Unix epoch: 2027-01-15T08:00:00.000Z, and monotonic time 0 for tests.
const T0: u64 = 1_800_000_000_000;

/// The controllable clock file of a session that [`clocked`] started.
fn clock_file(session: &Session) -> std::path::PathBuf {
    fs::canonicalize(session.directory.path())
        .unwrap()
        .join("clock")
}

/// Starts a session whose status detector reads the `test-hooks`
/// controllable clock, set to [`T0`]. Time stands still until the test
/// [`advance`]s it, so no sample is taken and no deadline passes unless a
/// test says so. The initial attach window reads it too, with no clock of
/// its own named, and is the product's five seconds here, not the standing
/// wait other sessions get; the start-up's clock stands still, and every
/// other daemon deadline stays real.
fn clocked(mode: &str) -> Session {
    clocked_with(mode, |_| {})
}

fn clocked_with(mode: &str, configure: impl FnOnce(&mut std::process::Command)) -> Session {
    Session::configured(mode, |command, home| {
        stand_status_clock(command, home);
        configure(command);
    })
}

/// Gives the daemon `command` starts in `home` the controllable clock of
/// [`clocked`], set to [`T0`].
pub(super) fn stand_status_clock(command: &mut std::process::Command, home: &std::path::Path) {
    fs::write(home.join("clock"), T0.to_string()).unwrap();
    command.env("CLIMON2_DAEMON_CLOCK", home.join("clock"));
    command.env_remove(climon2_test_term::give_up::first_attach().0);
}

/// Sets the controllable clock `ms` milliseconds after [`T0`], wakes the
/// daemon, and waits, bounded, until a daemon turn that read it has ended:
/// the daemon then acknowledges the value, and that turn's records are
/// queued before the answer to any later request.
fn advance(session: &Session, ms: u64) {
    move_clock(session, ms);
    await_clock(&clock_file(session), &(T0 + ms).to_string(), ms);
}

/// Sets the controllable clock `ms` milliseconds after [`T0`] and wakes the
/// daemon to read it.
fn move_clock(session: &Session, ms: u64) {
    let path = clock_file(session);
    let staged = path.with_extension("tmp");
    fs::write(&staged, (T0 + ms).to_string()).unwrap();
    fs::rename(&staged, &path).unwrap();
    wake(&path);
}

/// Wakes the daemon of the controllable clock at `path`, which once woken
/// sleeps while time stands still, so that its next turn reads its clocks
/// and the `.hold` file. A daemon that ended has nothing to read, so its
/// refusal is no failure.
fn wake(path: &std::path::Path) {
    let _ = UnixStream::connect(path.with_extension("wake"));
}

/// Wakes the daemon for the first time, and waits, bounded, until it sleeps
/// after that. From then on each value set by [`move_clock`] costs one turn:
/// before, the daemon may read a value on its own and be woken for it in a
/// later turn (#2654).
fn rested(session: &Session) {
    wake(&clock_file(session));
    turns(session);
}

/// Waits, bounded, until the daemon of `session`, woken before, sleeps with
/// nothing under way at the controllable clock's last value; and the turns
/// it had started then, and such sleeps it had taken, this one too. No clock
/// moved from then on shortens that sleep, so a test moves one only then
/// (#2654).
fn turns(session: &Session) -> (u64, u64) {
    let path = clock_file(session);
    let now = fs::read_to_string(&path).unwrap();
    give_up::wait_for(&format!("the daemon to sleep at {now}"), || {
        let slept = fs::read_to_string(path.with_extension("slept")).ok()?;
        // A line still being written has no end yet.
        let counts = slept.strip_suffix('\n')?.strip_prefix(&now)?;
        let (turns, sleeps) = counts.strip_prefix(' ')?.split_once(' ')?;
        Some((turns.parse().unwrap(), sleeps.parse().unwrap()))
    })
}

/// Holds the daemon at the start of its next turn, through the controllable
/// clock's `.hold` file, and waits, bounded, until the daemon says it is
/// held there: nothing it receives meanwhile is served.
fn hold(session: &Session) {
    let path = clock_file(session);
    let held = path.with_extension("held");
    let _ = fs::remove_file(&held);
    fs::write(path.with_extension("hold"), b"").unwrap();
    wake(&path);
    give_up::wait_for("the daemon to be held", || held.exists().then_some(()));
}

/// Sets the clock `ms` after [`T0`] while the daemon is held, then releases
/// it: its next turn reads that time and serves everything received while
/// held. Waits, bounded, until that turn has ended.
fn release_at(session: &Session, ms: u64) {
    let value = (T0 + ms).to_string();
    let path = clock_file(session);
    let staged = path.with_extension("tmp");
    fs::write(&staged, &value).unwrap();
    fs::rename(&staged, &path).unwrap();
    fs::remove_file(path.with_extension("hold")).unwrap();
    await_clock(&path, &value, ms);
}

fn await_clock(path: &std::path::Path, value: &str, ms: u64) {
    let acknowledged = path.with_extension("ack");
    give_up::wait_for(&format!("the clock to reach {ms}"), || {
        (fs::read_to_string(&acknowledged).unwrap_or_default() == value).then_some(())
    });
}

/// The command fixture's process ID, which it records, all at once, as it
/// starts. Waits, bounded, until it has: the daemon is ready once it
/// started the command, and the fixture may not have run yet (#1747).
fn fixture_pid(session: &Session) -> u32 {
    let path = session.directory.path().join("fixture-pid");
    let pid = give_up::wait_for("the fixture's process ID", || {
        fs::read_to_string(&path).ok()
    });
    pid.parse().unwrap()
}

/// Once the hang-up's SIGHUP ended the session's command, passes the
/// hang-up grace ([`Session::pass_grace`]): the command's result is the
/// signal's, never the SIGKILL that ends the grace.
fn pass_grace_after_sighup(session: &Session) {
    exited_unreaped(fixture_pid(session));
    session.pass_grace();
}

/// Waits until the command `pid` exited while its parent, the daemon, has
/// not reaped it yet: the daemon's next wait reaps it. A process that is
/// merely gone from the process table may still be exiting, and a daemon
/// that looks then finds its command running. On macOS, a command's exit
/// with output the daemon has not read waits for the daemon and then
/// discards that output, so there a test stages only an exit whose output
/// the daemon already read.
fn exited_unreaped(pid: u32) {
    give_up::wait_for("the command's exit", || reapable(pid).then_some(()));
}

/// Does `act` at the one moment a signal interrupts no wait of a daemon
/// whose ticks the hold file `tick-hold` holds: after a turn looked for what
/// signals say and before its wait begins (#1872, #2142). A SIGINT, which
/// the daemon ignores, ends its held wait and so starts a turn; ptrace stops
/// the daemon as it has looked at the tick hold, the last thing before the
/// next wait. `act` is given what sends the daemon a signal there.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn just_before_a_held_wait(session: &Session, act: impl FnOnce(&dyn Fn(libc::c_int))) {
    use std::os::unix::ffi::OsStrExt;
    // To the session loop's thread: a plain kill gives a signal to another
    // thread while this one is stopped.
    let signal = |signal: libc::c_int| {
        let loops = session.pid as libc::pid_t;
        let sent = unsafe { libc::syscall(libc::SYS_tgkill, loops, loops, signal) };
        assert_eq!(sent, 0);
    };
    let hold = session.directory.path().join("tick-hold");
    let hold = hold.as_os_str().as_bytes();
    let tracer = climon2_test_term::ptrace::Tracer::seize(session.pid);
    signal(libc::SIGINT);
    loop {
        let call = tracer.next_entry();
        if call.number == libc::SYS_statx as u64
            && tracer.memory(call.arguments[1], hold.len() as u64) == hold
        {
            break;
        }
    }
    tracer.finish_syscall();
    act(&signal);
    tracer.detach();
}

/// Whether the command `pid` exited, every thread of it, so that its
/// parent's next wait reaps it. Linux shows a process as a zombie as soon
/// as its main thread exited, while its other threads may still be
/// exiting and no wait can reap it yet: the libtest fixture exits from its
/// test thread. So it also requires that no other thread is left.
#[cfg(target_os = "linux")]
fn reapable(pid: u32) -> bool {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    status.lines().any(|line| line.starts_with("State:\tZ"))
        && status.lines().any(|line| line == "Threads:\t1")
}

/// Whether the command `pid` exited: macOS makes a process a zombie only
/// once all its threads exited. Its process information is gone earlier,
/// as soon as the process starts to exit.
#[cfg(not(target_os = "linux"))]
fn reapable(pid: u32) -> bool {
    let output = std::process::Command::new("/bin/ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .trim_start()
        .starts_with('Z')
}

/// The status `state`, changed `ms` after [`T0`], with `episode`.
fn status(state: StatusState, ms: u64, episode: Option<u64>) -> Status {
    let changed_at = Utc::from_unix_millis(T0 + ms).unwrap();
    Status::new(state, changed_at, episode.map(counter)).unwrap()
}

/// The Status changed record of `status`.
fn status_changed(status: Status) -> ServerMessage {
    ServerMessage::StatusChanged(StatusChanged::new(status).unwrap())
}

/// The next record is the Command final of `result`, and the stream then
/// ends with nothing more: a passive monitor connection's, or a revoked
/// attachment's.
fn assert_final_then_closed(stream: &mut UnixStream, result: &CommandResult) {
    assert_eq!(message(stream), command_final(result));
    assert_closed(stream);
}

/// The next record is a Fatal error with `code`, and the stream then ends.
fn assert_fatal(stream: &mut UnixStream, code: &str) {
    match message(stream) {
        ServerMessage::FatalError(FatalError(error)) => assert_eq!(error.code.as_str(), code),
        other => panic!("expected Fatal error {code}, got {other:?}"),
    }
    assert_closed(stream);
}

/// The bytes of a frame of `code` with `body` exactly as given, valid or not.
fn raw_frame(code: u8, body: &[u8]) -> Vec<u8> {
    let length = u32::try_from(body.len() + 1).unwrap();
    [&length.to_be_bytes()[..], &[code], body].concat()
}

/// The bytes of one encoded revision-1 frame.
fn encoded(frame: &Frame) -> Vec<u8> {
    raw_frame(frame.code(), frame.body())
}

/// Writes `bytes` in three-byte pieces. A hello answered on a newer
/// connection proves the daemon serviced this one, and read the piece, in
/// that or an earlier pass, before the next piece is written.
fn write_in_pieces(session: &Session, stream: &mut UnixStream, bytes: &[u8]) {
    for piece in bytes.chunks(3) {
        stream.write_all(piece).unwrap();
        drop(session.connect());
    }
}

/// A standalone Kill whose termination the session has committed to: the
/// hello `state` reports it terminating. Its Response arrives later. The
/// timers clock stands still from before the Kill
/// ([`Session::stand_timers`]), so the hang-up grace waits for
/// [`Session::pass_grace`].
fn committed_kill(session: &Session) -> UnixStream {
    session.stand_timers();
    let mut killer = peer(session);
    request(&mut killer, &kill(1, 1, &[]));
    terminating(session);
    killer
}

/// The standalone Kill's success arrives once the session ended with
/// `result`, then its stream ends.
fn assert_killed(killer: &mut UnixStream, result: &CommandResult) {
    assert_eq!(message(killer), termination::terminated(1, result));
    assert_closed(killer);
}

/// Ends `session` with a standalone Kill, confirmed once the daemon cleaned
/// up. The result is not checked: a command reading its terminal may end
/// by the hang-up's SIGHUP or by its own handling of the failed read. Once
/// the termination commits, the hang-up grace passes on the session's
/// timers clock ([`Session::pass_grace`]), running or standing still.
fn end_by_kill(mut session: Session) {
    session.stand_timers();
    let mut killer = peer(&session);
    request(&mut killer, &kill(1, 1, &[]));
    session.pass_grace();
    match message(&mut killer) {
        ServerMessage::Response(Response {
            request_id,
            outcome:
                Outcome::Ok(Success::Termination {
                    cleanup: Cleanup::Complete,
                    ..
                }),
        }) => assert_eq!(request_id, counter(1)),
        other => panic!("expected the Kill to succeed, got {other:?}"),
    }
    assert_closed(&mut killer);
    session.finish();
}
