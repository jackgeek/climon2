//! Command final and standalone Kill (#88): how the end of a session reaches
//! revision-1 connections.
use super::{
    advance, assert_closed, assert_final_then_closed, assert_killed, assert_rejected,
    assert_rejected_knowing, clocked, command_final, counter, exited, exited_unreaped, fixture_pid,
    frame, hold,
    interactive::{Attached, geometry, ready_attachment},
    kill, message, monitor, open, peer, release_at, request, signalled, terminating, title_changed,
};
use crate::Session;
use climon2_core::{
    protocol::HANGUP_GRACE,
    wire::{
        Acquire, AuthorityIds, Cleanup, CommandResult, Focus, GrantReason, Input, KnownResult,
        Leave, Mode, Outcome, PartialCleanup, PartialTermination, Ready, Resize, Response,
        ServerMessage, Success,
    },
};
use climon2_platform::process;
use climon2_test_term::give_up;
use climon2_test_term::hook_clock::StillClock;
use std::{fs, os::unix::net::UnixStream};

/// A standalone Kill's success: termination confirmed with `result` after
/// complete daemon cleanup.
pub(super) fn terminated(request_id: u64, result: &CommandResult) -> ServerMessage {
    let termination = Success::Termination {
        command_result: result.clone(),
        cleanup: Cleanup::Complete,
    };
    ServerMessage::Response(Response {
        request_id: counter(request_id),
        outcome: Outcome::Ok(termination),
    })
}

/// The next record fails Kill request 1 with `cleanup_failed`: the
/// termination's cleanup is incomplete, and it carries `result` when the
/// daemon knew one. The stream then ends.
fn assert_kill_failed(stream: &mut UnixStream, result: Option<CommandResult>) {
    let failure = match message(stream) {
        ServerMessage::Response(Response {
            request_id,
            outcome: Outcome::Failed(failure),
        }) if request_id == counter(1) => failure,
        other => panic!("expected the Kill to fail, got {other:?}"),
    };
    assert_eq!(failure.error().code.as_str(), "cleanup_failed");
    let incomplete = KnownResult::Termination(PartialTermination {
        command_result: result,
        cleanup: PartialCleanup::Incomplete,
    });
    assert_eq!(failure.known(), Some(&incomplete));
    assert_closed(stream);
}

/// COM-06 (Contract): exit zero, an arbitrary nonzero exit and a signal each
/// reach every opened revision-1 connection as exactly one Command final
/// with that result, and exit 143 is not signal 15. A passive monitor
/// connection's stream then ends; an interactive attachment's control ends
/// with the session (`session_ending`) and its stream closes.
#[test]
fn command_final_reports_each_exit_and_signal_once() {
    let cases = [
        ("exit", exited(0)),
        ("exit 143", exited(143)),
        ("signal 15", signalled(15)),
    ];
    for (script, result) in cases {
        let mut session = Session::start("script");
        let (mut watching, _) = monitor(&session, &[]);
        let mut attached = ready_attachment(&session, &[]);
        crate::issue(&session, script);
        assert_final_then_closed(&mut watching, &result);
        attached.ended(&result);
        session.finish();
    }
}

/// COM-03 (Contract, Kill cases) and COM-06 (Contract, signal): a
/// standalone Kill is a role of its own connection, not an attachment. It
/// commits the session's termination at once and is answered only after
/// the command's termination is confirmed and the daemon cleaned up: after
/// the real five-second hang-up grace, with its session metadata and socket
/// removed and the command gone. A second standalone Kill, sent late in
/// the grace, joins the same termination without restarting it, and both
/// are answered together. On the Kill's
/// connection, a later Kill or Open is `invalid_state`, as are Leave and
/// Acquire, with nothing opened; Input, Resize and Ready are `not_attached`,
/// and Focus, never selected, is `unsupported_capability`. The command
/// ignores SIGHUP, so SIGKILL ends it: the Kills and every Command final say
/// signal 9.
#[test]
fn a_standalone_kill_is_answered_after_termination_and_cleanup_and_later_kills_join_it() {
    let (mut session, clock) = crate::timed("ignore-hup");
    let mut attached = ready_attachment(&session, &[]);
    let (mut watching, _) = monitor(&session, &[]);
    let command = fixture_pid(&session);
    let mut first = peer(&session);
    request(&mut first, &kill(1, 1, &[]));
    terminating(&session);
    request(&mut first, &kill(2, 1, &[]));
    assert_rejected(&mut first, 2, "invalid_state");
    request(&mut first, &open(3, &[], &[], Mode::Monitor));
    assert_rejected(&mut first, 3, "invalid_state");
    request(
        &mut first,
        &Leave {
            request_id: counter(4),
        },
    );
    assert_rejected(&mut first, 4, "invalid_state");
    request(
        &mut first,
        &Acquire {
            request_id: counter(5),
        },
    );
    assert_rejected(&mut first, 5, "invalid_state");
    let authority = AuthorityIds {
        period: counter(1),
        restoration_id: counter(1),
    };
    let input = Input {
        request_id: counter(6),
        authority,
        payload: b"x".to_vec(),
    };
    super::send(&mut first, &input.to_frame());
    assert_rejected(&mut first, 6, "not_attached");
    let resize = Resize {
        request_id: counter(7),
        authority,
        geometry: geometry(100, 30),
    };
    request(&mut first, &resize);
    assert_rejected(&mut first, 7, "not_attached");
    let ready = Ready {
        request_id: counter(8),
        authority,
    };
    request(&mut first, &ready);
    assert_rejected(&mut first, 8, "not_attached");
    let focus = Focus {
        request_id: counter(9),
        authority,
        focused: true,
    };
    request(&mut first, &focus);
    assert_rejected(&mut first, 9, "unsupported_capability");
    // Connected before the grace can end, so both are served after cleanup
    // removes the socket too.
    let mut second = peer(&session);
    // The joining Kill goes out four seconds into the grace, as the
    // daemon's timers clock reads. A restarted grace would end at nine
    // seconds; the clock stops at five.
    crate::kept_at(&session, &clock, "hang-up grace", 4_000);
    request(&mut second, &kill(1, 1, &["daemon-wire-v1"]));
    let grace = u64::try_from(HANGUP_GRACE.as_millis()).unwrap();
    crate::kept_at(&session, &clock, "hang-up grace", grace - 1);
    assert!(
        process::start_time(command).unwrap().is_some(),
        "grace skipped"
    );
    clock.set(grace);

    let killed = signalled(9);
    assert_eq!(message(&mut first), terminated(1, &killed));
    assert!(!session.metadata.exists() && !session.socket.exists());
    assert_eq!(process::start_time(command).unwrap(), None);
    assert_closed(&mut first);
    assert_eq!(message(&mut second), terminated(1, &killed));
    assert_closed(&mut second);
    assert_final_then_closed(&mut watching, &killed);
    attached.ended(&killed);
    session.finish();
}

/// COM-06 (Contract, known-final result) and COM-05 (Contract, Initial
/// metadata case): once the daemon knows the command's result, a later
/// Open's Initial metadata carries it, and a rejected first role carries it
/// as `known_final`. Here the command exits while its only controller
/// withholds Ready, so the session lives on. During the grace of a Kill
/// that follows, an interactive Open is `session_terminating` and a Kill
/// requiring an unknown family `unsupported_capability`, each with the
/// result. The Kill then confirms the same result; the monitor that opened
/// after the exit receives it as its one Command final as the session ends
/// (#259), and no connection gets a second one.
#[test]
fn a_known_result_reaches_later_opens_and_rejected_first_roles() {
    let mut session = Session::start("script");
    let mut attached = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
    let (mut early, _) = monitor(&session, &[]);
    crate::issue(&session, "exit 7");
    let result = exited(7);
    assert_eq!(message(&mut early), command_final(&result));

    let mut late = peer(&session);
    request(&mut late, &open(1, &[], &[], Mode::Monitor));
    assert!(matches!(
        message(&mut late),
        ServerMessage::Response(Response {
            outcome: Outcome::Ok(Success::Opened { .. }),
            ..
        })
    ));
    let metadata = frame(&mut late);
    assert_eq!(metadata.code(), 0x41);
    assert_eq!(
        std::str::from_utf8(metadata.body()).unwrap(),
        concat!(
            r#"{"title":{"available":false,"value":null},"#,
            r#""status":{"available":false,"value":null},"#,
            r#""progress":{"available":false,"value":null},"#,
            r#""command_result":{"kind":"exit","code":7}}"#
        )
    );
    let mut later_revision = open(1, &[], &[], Mode::Monitor);
    later_revision.revision = 2;
    let mut refused = peer(&session);
    request(&mut refused, &later_revision);
    assert_rejected_knowing(&mut refused, 1, "unsupported_revision", Some(&result));
    assert_closed(&mut refused);

    session.stand_timers();
    let mut killer = peer(&session);
    request(&mut killer, &kill(1, 1, &[]));
    terminating(&session);
    let mut refused = peer(&session);
    request(
        &mut refused,
        &open(1, &[], &[], Mode::Interactive(geometry(91, 37))),
    );
    assert_rejected_knowing(&mut refused, 1, "session_terminating", Some(&result));
    assert_closed(&mut refused);
    let mut refused = peer(&session);
    request(&mut refused, &kill(1, 1, &["future-v9"]));
    assert_rejected_knowing(&mut refused, 1, "unsupported_capability", Some(&result));
    assert_closed(&mut refused);
    session.pass_grace();
    assert_eq!(message(&mut killer), terminated(1, &result));
    assert_closed(&mut killer);
    assert_closed(&mut early);
    assert_eq!(message(&mut late), command_final(&result));
    assert_closed(&mut late);
    attached.ended(&result);
    session.finish();
}

/// COM-06 (Fault, through the `end-hangup` test hook: a session ending
/// without final evidence) and COM-03 (Contract, Kill cases: a partial
/// result): when the daemon cannot confirm how the command ended, here
/// because the hook fails the end of its hang-up, no connection gets a
/// Command final. The monitor's stream just ends, and the attachment's
/// control ends with the session before its stream closes. The standalone
/// Kill fails with `cleanup_failed`, reporting no result and incomplete
/// cleanup.
#[test]
fn a_session_ending_without_final_evidence_sends_no_command_final() {
    let mut session = Session::configured("ignore-hup", |command, _| {
        command.env("CLIMON2_DAEMON_FAULT", "end-hangup");
    });
    let mut attached = ready_attachment(&session, &[]);
    let (mut watching, _) = monitor(&session, &[]);
    session.stand_timers();
    let mut killer = peer(&session);
    request(&mut killer, &kill(1, 1, &[]));
    session.pass_grace();
    assert_kill_failed(&mut killer, None);
    assert_closed(&mut watching);
    attached.session_ended();
    session.finish();
}

/// COM-06 (Fault, through the `end-hangup` test hook) and COM-03 (Contract,
/// Kill cases: a partial result): a Kill whose termination the daemon
/// cannot confirm still reports the result it already knew. Here the
/// command exits 7 while its only controller withholds Ready, a Kill
/// follows, and the hook fails the final kill of what remained of the
/// command's terminal session. The Kill fails with `cleanup_failed` and
/// incomplete cleanup, but with exit 7, as the monitor's Command final
/// reported it.
#[test]
fn a_failed_kill_keeps_the_result_the_daemon_knew() {
    let mut session = Session::configured("script", |command, _| {
        command.env("CLIMON2_DAEMON_FAULT", "end-hangup");
    });
    let mut attached = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
    let (mut watching, _) = monitor(&session, &[]);
    crate::issue(&session, "exit 7");
    let result = exited(7);
    assert_eq!(message(&mut watching), command_final(&result));
    session.stand_timers();
    let mut killer = peer(&session);
    request(&mut killer, &kill(1, 1, &[]));
    session.pass_grace();
    assert_kill_failed(&mut killer, Some(result.clone()));
    assert_closed(&mut watching);
    attached.ended(&result);
    session.finish();
}

/// COM-03 (Contract, Kill cases: a partial result) and COM-06 (Fault,
/// through the `cleanup` test hook): when the daemon's cleanup fails after
/// it confirmed how the command ended, a Kill fails with `cleanup_failed`
/// and incomplete cleanup, but carries that confirmed result, signal 9, as
/// every Command final did.
#[test]
fn a_failed_cleanup_fails_the_kill_but_keeps_the_confirmed_result() {
    let mut session = Session::configured("ignore-hup", |command, _| {
        command.env("CLIMON2_DAEMON_FAULT", "cleanup");
    });
    let mut attached = ready_attachment(&session, &[]);
    let (mut watching, _) = monitor(&session, &[]);
    session.stand_timers();
    let mut killer = peer(&session);
    request(&mut killer, &kill(1, 1, &[]));
    session.pass_grace();
    let killed = signalled(9);
    assert_kill_failed(&mut killer, Some(killed.clone()));
    assert_final_then_closed(&mut watching, &killed);
    attached.ended(&killed);
    session.finish();
}

/// COM-03 (Contract, Kill cases) and COM-06 (Fault, through the
/// `pty-write` test hook): an authoritative failure of the session, here a
/// failed write of the controller's Input to the command's terminal, ends
/// it but does not by itself fail a Kill. Once the daemon confirmed how the
/// command ended (it ignores SIGHUP, so SIGKILL after the grace) and its
/// cleanup completed, a standalone Kill sent during the grace succeeds with
/// signal 9, and the controller's and the monitor's Command final say the
/// same.
#[test]
fn a_kill_succeeds_after_a_session_failure_once_termination_is_confirmed() {
    let mut session = Session::configured("ignore-hup", |command, _| {
        command.env("CLIMON2_DAEMON_FAULT", "pty-write");
    });
    let mut controlling = ready_attachment(&session, &[]);
    let (mut watching, _) = monitor(&session, &[]);
    session.stand_timers();
    controlling.typed(b"go\n");
    terminating(&session);
    let mut killer = peer(&session);
    request(&mut killer, &kill(1, 1, &[]));
    // Its hello probe, answered after the Kill was read, proves the Kill
    // joined the termination before the grace ends.
    session.pass_grace();
    let killed = signalled(9);
    assert_killed(&mut killer, &killed);
    controlling.ended(&killed);
    assert_final_then_closed(&mut watching, &killed);
    session.finish();
}

/// COM-06 (Fault: the end of the command's output while it still runs):
/// the end of the command's terminal output is not final evidence. The
/// command closes its terminal and keeps running; once the daemon has read
/// the end of its output, a monitor that opens reports no command result
/// in its Initial metadata, and the monitor opened before has received
/// nothing. Only the command's exit, 3, reaches both and the controller, as
/// one Command final.
#[test]
fn the_end_of_the_commands_output_while_it_runs_is_no_final_result() {
    let mut session = Session::start("close-terminal");
    let mut controlling = ready_attachment(&session, &[]);
    let (mut early, _) = monitor(&session, &[]);
    let closed = session.directory.path().join("terminal-closed");
    let reached = climon2_test_term::give_up::poll_for(|| (closed.exists()).then_some(()));
    assert!(reached.is_some(), "the command kept its terminal");
    // The daemon reads the command's terminal right after it answers this
    // hello, so the Open below is served after it read the end of output.
    let mut late = peer(&session);
    request(&mut late, &open(1, &[], &[], Mode::Monitor));
    assert!(matches!(
        message(&mut late),
        ServerMessage::Response(Response {
            outcome: Outcome::Ok(Success::Opened { .. }),
            ..
        })
    ));
    let metadata = frame(&mut late);
    assert_eq!(metadata.code(), 0x41);
    assert_eq!(
        std::str::from_utf8(metadata.body()).unwrap(),
        concat!(
            r#"{"title":{"available":false,"value":null},"#,
            r#""status":{"available":false,"value":null},"#,
            r#""progress":{"available":false,"value":null},"command_result":null}"#
        )
    );
    fs::write(session.directory.path().join("finish"), b"").unwrap();
    let result = exited(3);
    assert_final_then_closed(&mut early, &result);
    assert_final_then_closed(&mut late, &result);
    controlling.ended(&result);
    session.finish();
}

/// COM-06 (Contract: Command final means no more output follows): the
/// command sets a title, prints its last line and exits 3. The ready
/// controller receives every Display holding the last line, and a passive
/// monitor that selected `title-v1` the new title, before their Command
/// final. On macOS the command's exit waits for the daemon to read that
/// output; on Linux the daemon may reap the command first and drains it
/// after the reap (see the Linux-only test below).
#[test]
fn command_final_follows_the_last_output_of_a_command_that_exits() {
    let mut session = Session::start("script");
    let mut attached = ready_attachment(&session, &[]);
    let (mut watching, _) = monitor(&session, &["title-v1"]);
    crate::issue(&session, "title done");
    crate::issue(&session, "text last line");
    crate::issue(&session, "exit 3");
    let result = exited(3);
    assert_eq!(title_changed(&mut watching), Some("done".into()));
    assert_final_then_closed(&mut watching, &result);
    assert_eq!(attached.next_after_display(), command_final(&result));
    let before_final = attached.display.clone();
    attached.session_ended();
    assert_eq!(crate::count(&before_final, b"last line"), 1);
    session.finish();
}

/// COM-06 (Contract: Command final means no more output follows), Linux:
/// the command's last output reaches every opened connection before its
/// Command final, even when the daemon learns of the exit before it reads
/// that output. The daemon is stopped while the command sets a title,
/// prints its last line and exits 3, so all three are waiting for it as it
/// resumes. The ready controller receives every Display holding the last
/// line, and a passive monitor that selected `title-v1` the new title,
/// before their Command final. Linux only: Linux keeps a closed terminal's
/// unread output readable, while the macOS kernel discards it when the
/// command's last close of its terminal finds no reader within 0.6 s, so
/// with the daemon stopped there is nothing left to deliver there.
#[cfg(target_os = "linux")]
#[test]
fn command_final_follows_the_commands_last_output() {
    let mut session = Session::start("script");
    let mut attached = ready_attachment(&session, &[]);
    let (mut watching, _) = monitor(&session, &["title-v1"]);
    let command = fixture_pid(&session);
    while_stopped(&session, || {
        crate::issue(&session, "title done");
        crate::issue(&session, "text last line");
        crate::issue(&session, "exit 3");
        exited_unreaped(command);
    });
    let result = exited(3);
    assert_eq!(title_changed(&mut watching), Some("done".into()));
    assert_final_then_closed(&mut watching, &result);
    assert_eq!(attached.next_after_display(), command_final(&result));
    let before_final = attached.display.clone();
    attached.session_ended();
    assert_eq!(crate::count(&before_final, b"last line"), 1);
    session.finish();
}

/// COM-06 (Contract: Command final means no more output follows) and
/// COM-03 (Contract, Kill cases): a Kill that arrives after the command
/// exited but before its output drained waits for the drain. The daemon is
/// held between two turns ([`hold`]) while the command sets a title, prints
/// its last line and exits 3, and while a hello and a standalone Kill are
/// sent in one go, so the daemon's next turn serves the Kill before it
/// reads that output. The ready controller still receives every Display
/// holding the last line, and a passive monitor that selected `title-v1`
/// the new title, before their Command final with exit 3; the Kill then
/// confirms that result. Linux only, for the reason
/// `command_final_follows_the_commands_last_output` gives.
#[cfg(target_os = "linux")]
#[test]
fn a_kill_during_the_drain_lets_the_commands_last_output_through() {
    // The timers clock stands still too, so the hang-up grace the drain's
    // end begins waits for `pass_grace` (#1811).
    let (mut session, _timers) = crate::timed_with("script", super::stand_status_clock);
    let mut attached = ready_attachment(&session, &[]);
    let (mut watching, _) = monitor(&session, &["title-v1"]);
    let command = fixture_pid(&session);
    hold(&session);
    crate::issue(&session, "title done");
    crate::issue(&session, "text last line");
    crate::issue(&session, "exit 3");
    exited_unreaped(command);
    let mut killing = connected(&session);
    crate::send_hello(&mut killing);
    request(&mut killing, &kill(1, 1, &[]));
    release_at(&session, 1);
    let result = exited(3);
    assert_eq!(title_changed(&mut watching), Some("done".into()));
    assert_eq!(message(&mut watching), command_final(&result));
    // The drain is over, so the hang-up the Kill waited for has begun.
    session.pass_grace();
    assert_closed(&mut watching);
    assert_eq!(attached.next_after_display(), command_final(&result));
    let before_final = attached.display.clone();
    attached.session_ended();
    assert_eq!(crate::count(&before_final, b"last line"), 1);
    crate::receive_hello(&mut killing);
    assert_eq!(message(&mut killing), terminated(1, &result));
    assert_closed(&mut killing);
    session.finish();
}

/// Stops the daemon process, runs `during` and lets it go on.
#[cfg(target_os = "linux")]
fn while_stopped<T>(session: &Session, during: impl FnOnce() -> T) -> T {
    let daemon = i32::try_from(session.pid).unwrap();
    assert_eq!(unsafe { libc::kill(daemon, libc::SIGSTOP) }, 0);
    let value = during();
    assert_eq!(unsafe { libc::kill(daemon, libc::SIGCONT) }, 0);
    value
}

/// The daemon's clock, in milliseconds, as [`opened_as_the_drain_ends`]
/// releases it.
const RELEASED: u64 = 1;

/// A screen and history whose restoration takes many Display frames: 5,000
/// rows of 90 cells in alternating colours, about 2.7 MB, then `tail-line`.
/// A first attachment receives it all live, so the daemon has read it, and
/// leaves. A passive monitor connection registers only after that Leave was
/// answered, so the Leave promotes nobody and the session is detached: a
/// registration alone never takes over a detached session. The daemon of
/// the [`clocked`] session is then held between two turns ([`hold`]) while
/// the command exits 3 and a hello and an interactive Open at 91x37 are
/// sent in one go. Its next turn, at [`RELEASED`] on its clock, accepts the
/// connection and grants the Open before it reaps the command and reads
/// the end of its output, ending the drain. Returns the monitor connection
/// and the Open's stream, its hello reply unread.
///
/// A hold, not a stopped process: a daemon stopped part-way through a turn,
/// after its look for new connections, resumes in that turn, reaps the
/// command and ends the drain, and with nobody attached it ends the session
/// and exits before it accepts the Open's connection (#1714).
fn opened_as_the_drain_ends(session: &Session) -> (UnixStream, UnixStream) {
    let mut first = ready_attachment(session, &[]);
    crate::issue(session, "colors 5000");
    crate::issue(session, "text tail-line");
    first.until_displayed(b"tail-line", 1);
    first.leave();
    let (watching, _) = monitor(session, &[]);
    let command = fixture_pid(session);
    hold(session);
    crate::issue(session, "exit 3");
    exited_unreaped(command);
    let mut stream = connected(session);
    crate::send_hello(&mut stream);
    request(
        &mut stream,
        &open(1, &[], &[], Mode::Interactive(geometry(91, 37))),
    );
    release_at(session, RELEASED);
    (watching, stream)
}

/// A connection to the session's socket, made while its daemon may be held:
/// nothing sent on it yet, and reads that give up only on a hung test.
fn connected(session: &Session) -> UnixStream {
    let stream = UnixStream::connect(&session.socket).unwrap();
    give_up::limit_reads(&stream);
    stream
}

/// Whether the daemon has sent nothing yet that waits on `stream`.
fn nothing_sent(mut stream: &UnixStream) -> bool {
    stream.set_nonblocking(true).unwrap();
    let read = std::io::Read::read(&mut stream, &mut [0; 1]).map_err(|error| error.kind());
    stream.set_nonblocking(false).unwrap();
    read == Err(std::io::ErrorKind::WouldBlock)
}

/// COM-06 (Contract: Command final means no more output follows) and
/// COM-05 (Contract, interactive order): a restoration still in progress
/// when the command's output drained delivers all of its Display, and its
/// Restoration complete, before Command final. The restoration of a large
/// screen and history begins in the pass that ends the drain
/// ([`opened_as_the_drain_ends`]). The attachment receives the whole
/// restoration, `tail-line` included, then Command final with exit 3 while
/// it has not confirmed Ready, as does the passive monitor connection,
/// which registered after the first attachment's Leave and so was never
/// promoted. Ready then ends the session, a committed termination, which
/// promotes nobody: the monitor's stream ends after its Command final.
#[test]
fn a_restoration_in_progress_when_the_drain_ends_completes_before_command_final() {
    let mut session = clocked("script");
    let (mut watching, mut stream) = opened_as_the_drain_ends(&session);
    crate::receive_hello(&mut stream);
    let mut attached = Attached::opened(stream, geometry(91, 37));
    assert_eq!(crate::count(&attached.display, b"tail-line"), 1);
    let result = exited(3);
    assert_eq!(attached.next_after_display(), command_final(&result));
    attached.confirm_ready();
    attached.session_ended();
    assert_final_then_closed(&mut watching, &result);
    session.finish();
}

/// A ready controller whose 600-column host is wider than the session's
/// 500-column limit, so it is served a derived presentation.
fn derived_controller(session: &Session) -> Attached {
    let mut attached = Attached::open(session, geometry(600, 37), &[], geometry(500, 37));
    attached.confirm_ready();
    attached.until_displayed(b"fixture-ready", 1);
    attached
}

/// The synchronized update the command began on `session`'s timers clock,
/// standing still at 0, is kept at 0 and at 149 ms; at 150 ms its latch
/// expires. The controller's next records are then any Display, then
/// Command final with exit 3; `held-frame` was displayed once before it.
/// Then its control ends with the session.
fn held_frame_then_final(session: &Session, clock: &StillClock, mut attached: Attached) {
    crate::kept_at(session, clock, "synchronized update", 0);
    crate::kept_at(session, clock, "synchronized update", 149);
    clock.set(150);
    assert_eq!(attached.next_after_display(), command_final(&exited(3)));
    assert_eq!(crate::count(&attached.display, b"held-frame"), 1);
    attached.session_ended();
}

/// COM-06 (Contract: Command final means no more output follows): the
/// update a controller under derived presentation is owed, held back by a
/// synchronized update, reaches it before Command final, which waits for
/// the update's latch to expire. The command begins a synchronized update
/// it never ends, prints `held-frame` and exits 3, all from one script
/// read, so the command's output usually drains well inside the latch. The
/// [`derived_controller`] receives `held-frame` as Display before its
/// Command final, only once the daemon's timers clock reaches the latch's
/// 150 ms, and only then its release and Control revoked. The Linux-only
/// test below ends the drain inside the latch every time.
#[test]
fn a_synchronized_update_open_at_exit_reaches_a_derived_controller_before_command_final() {
    let (mut session, clock) = crate::timed("script");
    let attached = derived_controller(&session);
    crate::issue(&session, "sync\ntext held-frame\nexit 3");
    held_frame_then_final(&session, &clock, attached);
    session.finish();
}

/// COM-06 (Contract: Command final means no more output follows), Linux:
/// as above, but the drain always ends while the update is open. The
/// daemon is stopped while the command begins the update, prints
/// `held-frame` and exits 3, so the daemon reads all three, then the end of
/// the output, as it resumes. Linux only: Linux keeps a closed terminal's
/// unread output readable, while the macOS kernel discards it when no
/// reader takes it within its close timeout (0.6 s), so the stopped daemon
/// would never read the update.
#[cfg(target_os = "linux")]
#[test]
fn a_held_synchronized_update_reaches_a_derived_controller_before_command_final() {
    let (mut session, clock) = crate::timed("script");
    let attached = derived_controller(&session);
    let command = fixture_pid(&session);
    while_stopped(&session, || {
        crate::issue(&session, "sync");
        crate::issue(&session, "text held-frame");
        crate::issue(&session, "exit 3");
        exited_unreaped(command);
    });
    held_frame_then_final(&session, &clock, attached);
    session.finish();
}

/// How many bytes the daemon wrote to `stream` that its reader has not
/// read (`FIONREAD`).
fn unread_bytes(stream: &UnixStream) -> usize {
    use std::os::fd::AsRawFd;
    let mut count: libc::c_int = 0;
    // SAFETY: FIONREAD writes one int, into `count`.
    let result = unsafe { libc::ioctl(stream.as_raw_fd(), libc::FIONREAD, &raw mut count) };
    assert_eq!(result, 0);
    usize::try_from(count).unwrap()
}

/// Moves the daemon's clock on 1 ms a turn, from `released`, the clock of
/// the turn that granted `stalled`, until a turn writes no further byte to
/// `stalled`, whose reader never reads: its socket is full, so nothing
/// more is ever written to it. Returns the clock `last` of the turn before
/// that one: the daemon wrote to `stalled` last at `last - 1` or `last`.
/// The daemon produces at most 1 MiB of a restoration ahead of its reader,
/// so a few turns fill the socket.
fn filled(session: &Session, stalled: &UnixStream, released: u64) -> u64 {
    let mut written = unread_bytes(stalled);
    let mut clock = released;
    give_up::wait_for("the stalled reader's socket to fill", || {
        clock += 1;
        advance(session, clock);
        let before = std::mem::replace(&mut written, unread_bytes(stalled));
        (written == before).then_some(clock - 1)
    })
}

/// COM-06 (Contract: Command final is still sent within the existing
/// bounds), COM-05 (Contract: a promotion's grant precedes its restoration),
/// CTL-04 (Contract: the controller's loss promotes the newest
/// registration) and LIM-01 (Contract: the five seconds without progress
/// bound a revision-1 reader): a restoration whose reader stalls holds
/// Command final only until that reader is lost. The restoration of a
/// large screen and history begins in the pass that ends the drain
/// ([`opened_as_the_drain_ends`]), and its reader never reads, not even its
/// hello reply. The restoration is larger than the restoration window and
/// the socket's buffer together, so it cannot complete. The daemon's clock
/// moves on a millisecond a turn until the reader's socket is full
/// ([`filled`]); 4,999 ms at most after the reader last took bytes, the
/// daemon still holds everything back, and the passive monitor connection
/// has received nothing. Five seconds after it, the daemon loses the
/// attachment. No attachment remains, so the passive monitor connection
/// is promoted: Control granted (`successor`) at the session's 91x37 under
/// period 3 and restoration 3, after the first attachment's and the
/// stalled one's, then its restoration of the same screen, `tail-line`
/// included, through Restoration complete. Only then comes Command final
/// with exit 3. The command exited by itself, so the session goes on until
/// its new controller confirms Ready, then releases its presentation,
/// revokes control (`session_ending`) and ends its stream.
#[test]
fn a_stalled_restoration_holds_command_final_only_until_its_reader_is_lost() {
    let mut session = clocked("script");
    let (watching, stalled) = opened_as_the_drain_ends(&session);
    let last = filled(&session, &stalled, RELEASED);
    advance(&session, last + 4_998);
    assert!(nothing_sent(&watching));
    advance(&session, last + 5_000);
    let mut promoted = Attached::passive(watching);
    promoted.granted(GrantReason::Successor, geometry(91, 37));
    let promotion = AuthorityIds {
        period: counter(3),
        restoration_id: counter(3),
    };
    assert_eq!(promoted.authority(), promotion);
    assert_eq!(crate::count(&promoted.display, b"tail-line"), 1);
    assert_eq!(promoted.next_after_display(), command_final(&exited(3)));
    promoted.confirm_ready();
    promoted.session_ended();
    drop(stalled);
    session.finish();
}

/// A session whose command ignores SIGHUP and whose daemon holds its ticks
/// from its start (`CLIMON2_DAEMON_TICK_HOLD`), on a timers clock standing
/// still ([`crate::timed_with`]): a held tick lasts a real hour on the
/// terminal's wait, but no deadline passes in real time (#1811).
fn holding_ticks() -> (Session, StillClock) {
    crate::timed_with("ignore-hup", |command, home| {
        fs::write(home.join("tick-hold"), b"").unwrap();
        command.env("CLIMON2_DAEMON_TICK_HOLD", home.join("tick-hold"));
    })
}

/// Once SIGTERM was sent to the daemon of [`holding_ticks`], the session
/// ends at its hang-up grace and not before it: it is still there, its
/// command hung up, one millisecond short of the grace, and gone, its
/// command killed and everything cleaned up, once the grace has passed.
///
/// Until then the loop looks again every 2 ms, its usual tick. A clock
/// standing still cuts any longer look short, so a daemon that still held
/// its ticks after the hang-up would end here all the same, though it would
/// not on the system's clock: only the length its log says tells the two
/// apart (#1874).
///
/// The signal alone is not sure to start the turn that sees it: one that
/// comes after a turn looked for it and before the turn's wait begins
/// interrupts nothing, and the held wait then lasts until the command's
/// output or end (#1872). So the command prints from after the signal until
/// the hang-up, and that output starts a turn whichever moment the signal
/// came at.
fn ends_at_its_grace(mut session: Session, timers: &StillClock) {
    fs::write(session.directory.path().join("output-asked"), b"").unwrap();
    terminating(&session);
    let grace = u64::try_from(HANGUP_GRACE.as_millis()).unwrap();
    timers.set(grace - 1);
    let kept = format!(
        "test hook: hang-up grace kept at {} ms on a clock standing still",
        grace - 1
    );
    give_up::wait_for(&kept, || {
        // Fails at once when the daemon has already ended.
        terminating(&session);
        crate::daemon_log(&session).contains(&kept).then_some(())
    });
    timers.set(grace);
    session.finish();
    // Checked once the daemon has ended: a test that fails before it moved
    // the clock past the grace leaves its session waiting there.
    let log = crate::daemon_log(&session);
    let ticked = "test hook: looks again after 2 ms on a clock standing still";
    assert!(log.contains(ticked), "ticks held after the hang-up: {log}");
}

/// #1837: a daemon whose ticks the `CLIMON2_DAEMON_TICK_HOLD` hook holds
/// from its start still ends at its hang-up grace after SIGTERM. The hold
/// lasts only while the terminal is open: once the hang-up closed it, no
/// output can end a wait, so the loop turns at its usual pace and reaches
/// its grace.
#[test]
fn sigterm_ends_a_daemon_holding_its_ticks_at_its_grace() {
    let (session, timers) = holding_ticks();
    fixture_pid(&session);
    assert_eq!(unsafe { libc::kill(session.pid as i32, libc::SIGTERM) }, 0);
    ends_at_its_grace(session, &timers);
}

/// #1872: the same when SIGTERM comes at the one moment it interrupts no
/// wait, after a turn looked for it and before the turn's wait begins. A
/// SIGINT, which the daemon ignores, ends its held wait and so starts a
/// turn; ptrace stops the daemon as it has looked at the tick hold, the
/// last thing before the next wait, and SIGTERM comes there.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[test]
fn sigterm_just_before_a_held_wait_ends_the_daemon_at_its_grace() {
    let (session, timers) = holding_ticks();
    // To the session loop's thread: a plain kill gives a signal to another
    // thread while this one is stopped.
    let signal = |signal: libc::c_int| {
        let loops = session.pid as libc::pid_t;
        let sent = unsafe { libc::syscall(libc::SYS_tgkill, loops, loops, signal) };
        assert_eq!(sent, 0);
    };
    let hold = session.directory.path().join("tick-hold");
    let hold = std::os::unix::ffi::OsStrExt::as_bytes(hold.as_os_str());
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
    signal(libc::SIGTERM);
    tracer.detach();
    ends_at_its_grace(session, &timers);
}
