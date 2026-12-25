//! Daemon lifecycle over revision 1 (#103), exit and termination: early
//! exits, the final drain, unexpected departures and the hang-up grace,
//! Kill in its harder cases, PTY write failure and job-control cleanup.
use super::{
    advance, assert_closed, assert_final_then_closed, assert_killed, clocked, command_final,
    committed_kill, counter, exited, exited_unreaped, fixture_pid, hold,
    interactive::{Attached, geometry, ready_attachment},
    kill, message, monitor, open, peer, raw_frame, release_at, request, signalled, status,
    status::Watcher,
    terminating,
};
use crate::{ID, Session};

/// The last millisecond of the hang-up grace, on the daemon's timers clock.
const GRACE_LAST: u64 = HANGUP_GRACE.as_millis() as u64 - 1;
use climon2_core::{
    hello::{HelloExtensions, Lifecycle},
    protocol::{HANGUP_GRACE, PTY_DRAIN_CAP, PTY_DRAIN_IDLE, read_frame},
    wire::{self, CommandResult, ControlRecord, Input, Leave, Mode, ServerMessage, StatusState},
};
use climon2_platform::process;
use climon2_test_term::{give_up, hook_clock::StillClock};
use std::{fs, io::Write, os::unix::net::UnixStream};

/// COM-06 (Contract, known-final result) and COM-05 (Contract, Initial metadata
/// case).
/// #20 over revision 1, an early exit: the command prints its last bytes
/// and exits 43 before anything attaches, as passive Opens' Initial
/// metadata shows once the daemon knows it. An interactive Open made after
/// that carries the result in its Initial metadata, and its restoration
/// holds the last bytes once. The session still counts it as its
/// controller and ends only once it confirms Ready: it then receives the
/// held result as its one Command final (#259), its control ends with the
/// session, and its stream closes.
#[test]
fn an_early_exit_reaches_a_later_attachment_through_its_restoration() {
    let mut session = Session::start("early");
    result_known(&session, &exited(43));
    let mut attached = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
    assert_eq!(attached.initial_result, Some(exited(43)));
    assert_eq!(crate::count(&attached.display, b"early-final"), 1);
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Attached, 1, true)
    );
    attached.confirm_ready();
    attached.ended(&exited(43));
    session.finish();
}

/// COM-06 (Contract, every opened connection gets exactly one Command
/// final), #259: the command exits 43 before anything attaches. A monitor
/// open at the exit receives the Command final at once; a monitor and an
/// interactive attachment that open after it learn the result from their
/// Initial metadata. When the attachment confirms Ready the session ends,
/// and each of those two receives the held result as Command final, the
/// attachment before its control ends with the session. The first monitor
/// receives no second one, and every stream ends.
#[test]
fn an_attachment_confirming_ready_publishes_a_held_result_to_every_connection_once() {
    let mut session = Session::start("script");
    let (mut earlier, _) = monitor(&session, &[]);
    crate::issue(&session, "exit 43");
    assert_eq!(message(&mut earlier), command_final(&exited(43)));
    let mut later = late_monitor(&session, &exited(43));
    let mut attached = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
    assert_eq!(attached.initial_result, Some(exited(43)));
    attached.confirm_ready();
    attached.ended(&exited(43));
    assert_eq!(message(&mut later), command_final(&exited(43)));
    assert_closed(&mut later);
    assert_closed(&mut earlier);
    session.finish();
}

/// COM-06 (Contract, every opened connection gets exactly one Command
/// final) and COM-03 (Contract, Kill cases), #259: the command exits 43
/// while only passive monitor connections watch, and a standalone Kill ends
/// the session while it still holds the exit for its initial attachment.
/// The monitor open at the exit received the Command final at once and
/// receives no second one; the monitor that opened after the exit, and
/// learned the result from its Initial metadata, receives it as Command
/// final when the session ends. The Kill confirms that result, and every
/// stream ends.
#[test]
fn a_kill_during_the_hold_publishes_the_held_result_to_every_monitor_once() {
    let mut session = Session::start("script");
    let (mut earlier, _) = monitor(&session, &[]);
    crate::issue(&session, "exit 43");
    assert_eq!(message(&mut earlier), command_final(&exited(43)));
    let mut later = late_monitor(&session, &exited(43));
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Starting, 0, false)
    );
    let mut killer = committed_kill(&session);
    session.pass_grace();
    assert_killed(&mut killer, &exited(43));
    assert_eq!(message(&mut later), command_final(&exited(43)));
    assert_closed(&mut later);
    assert_closed(&mut earlier);
    session.finish();
}

/// A passive monitor connection opened after the command's result was
/// final: its Initial metadata carries `result`.
fn late_monitor(session: &Session, result: &CommandResult) -> UnixStream {
    let mut stream = peer(session);
    request(&mut stream, &open(1, &[], &[], Mode::Monitor));
    assert!(matches!(message(&mut stream), ServerMessage::Response(_)));
    let ServerMessage::InitialMetadata(metadata) = message(&mut stream) else {
        panic!("no Initial metadata after the Open response");
    };
    assert_eq!(metadata.command_result(), Some(result));
    stream
}

/// HDL-01 (Contract layer, ordinary case), on the controllable clock: a
/// command that ends before anyone attaches keeps the session for the
/// five-second initial attach window, then it ends. The daemon knows the
/// result, as a monitor that leaves at once shows, and the session stays
/// `starting` with nobody attached one millisecond before the window
/// closes; at five seconds it ends.
#[test]
fn an_unattached_session_ends_after_the_initial_deadline() {
    let mut session = clocked("early");
    result_known(&session, &exited(43));
    advance(&session, 4_999);
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Starting, 0, false)
    );
    advance(&session, 5_000);
    session.finish();
}

/// #1247: a session daemon named a clock for its wait for a first client
/// (`CLIMON2_DAEMON_ATTACH_CLOCK`) waits on that clock alone: its own clock
/// moving a minute on leaves it `starting`. On that clock, standing still,
/// the wait is the product's five seconds: 1 ms short of them the daemon has
/// checked them and the session is still `starting`, and at them it ends.
#[test]
fn the_wait_for_a_first_client_runs_on_the_clock_named_for_it() {
    let mut attach = None;
    let mut session = crate::Session::configured("exit", |command, home| {
        super::stand_status_clock(command, home);
        let stopped = StillClock::stopped(home.join("attach-clock"));
        command.env(climon2_platform::daemon::ATTACH_CLOCK, stopped.file());
        attach = Some(stopped);
    });
    let attach = attach.unwrap();
    for ms in [0, 60_000] {
        advance(&session, ms);
        assert_eq!(
            crate::advertised_state(&session),
            (Lifecycle::Starting, 0, false)
        );
    }
    // Every reading is 0 until the clock is moved: once the wait has been
    // kept there, it began at 0.
    crate::kept_at(&session, &attach, "first attach", 0);
    crate::kept_at(&session, &attach, "first attach", 4_999);
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Starting, 0, false)
    );
    session.stand_timers();
    attach.set(5_000);
    session.pass_grace();
    session.finish();
}

/// COM-06 (Contract, every opened connection gets exactly one Command
/// final) and CTL-01 (Contract, watching is not attaching), #259: the
/// command exits 43 while only passive monitor connections watch, so the
/// session holds its exit for the initial attachment and stays `starting`.
/// The monitor that watched before the exit receives the Command final at
/// once. One that opens after it learns the result in its Initial metadata
/// (`status-v1`'s final `failed` status) and receives its own Command final,
/// with that final status, only when the five-second initial deadline ends
/// the session. No monitor receives a second one, and both streams end.
#[test]
fn the_initial_deadline_publishes_a_held_result_to_every_monitor_once() {
    let mut session = clocked("script");
    let (mut earlier, _) = monitor(&session, &[]);
    crate::issue(&session, "exit 43");
    assert_eq!(message(&mut earlier), command_final(&exited(43)));
    let (mut later, initial) = Watcher::open(&session);
    assert_eq!(initial, status(StatusState::Failed, 0, None));
    advance(&session, 4_999);
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Starting, 0, false)
    );
    advance(&session, 5_000);
    later.ended(&exited(43), 0);
    assert_closed(&mut earlier);
    session.finish();
}

/// #1253: SIGTERM ends at once a session that holds its exit for a first
/// client. The command exited 43 and only passive monitor connections watch,
/// which is not attaching. The test's clock stands still, so the initial
/// attach window never closes, and no hang-up precedes the end. The monitor
/// that opened after the exit receives the held result as Command final, the
/// earlier one no second one, and the session leaves no metadata or socket.
#[test]
fn sigterm_ends_at_once_a_session_held_for_its_first_client() {
    let mut session = clocked("script");
    let (mut earlier, _) = monitor(&session, &[]);
    crate::issue(&session, "exit 43");
    assert_eq!(message(&mut earlier), command_final(&exited(43)));
    let mut later = late_monitor(&session, &exited(43));
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Starting, 0, false)
    );
    sigterm(&session);
    gone_with_no_hang_up(&session);
    assert_final_then_closed(&mut later, &exited(43));
    assert_closed(&mut earlier);
    session.finish();
}

/// #1253: the command's exit and SIGTERM reach the daemon between the same
/// two turns, as when a shutdown signals every process at once. Nobody is
/// attached, so the session ends at once, as for an exit the daemon knew of:
/// it does not hang up a command that is gone.
#[test]
fn sigterm_ends_at_once_a_session_whose_exit_the_daemon_had_not_seen() {
    let mut session = clocked("script");
    let (mut watcher, _) = monitor(&session, &[]);
    hold(&session);
    crate::issue(&session, "exit 43");
    fixture_exited(&session);
    sigterm(&session);
    release_at(&session, 1);
    gone_with_no_hang_up(&session);
    assert_final_then_closed(&mut watcher, &exited(43));
    session.finish();
}

/// #1253: SIGTERM takes nothing from an attached client. It comes after the
/// command's exit and before the daemon read the command's last output. The
/// client has not confirmed Ready: it still receives that output, once, then
/// the Command final. The session goes on, attached, until its Ready, here
/// to just before the restoration deadline on the daemon's clock, and only
/// then ends, with no hang-up. Linux only: Linux keeps a closed
/// terminal's unread output readable, while the macOS kernel discards it
/// when the command's last close of its terminal finds no reader within
/// 0.6 s, so on macOS no output is left to read after the exit of a command
/// whose daemon was held (see `command_final_follows_the_commands_last_output`).
#[cfg(target_os = "linux")]
#[test]
fn sigterm_after_the_exit_leaves_an_attached_client_the_last_output() {
    let mut session = clocked("early-after-restore");
    let mut attached = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
    hold(&session);
    fs::write(session.directory.path().join("finish-early"), b"").unwrap();
    fixture_exited(&session);
    sigterm(&session);
    release_at(&session, 1);
    assert_eq!(attached.next_after_display(), command_final(&exited(43)));
    assert_eq!(crate::count(&attached.display, b"early-final"), 1);
    advance(&session, 29_999);
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Attached, 1, true)
    );
    attached.confirm_ready();
    attached.session_ended();
    gone_with_no_hang_up(&session);
    session.finish();
}

/// Asks the session daemon to terminate.
fn sigterm(session: &Session) {
    assert_eq!(unsafe { libc::kill(session.pid as i32, libc::SIGTERM) }, 0);
}

/// Waits until the command fixture exited, though the daemon has not reaped
/// it yet: the daemon's next look finds the exit, not a running command.
fn fixture_exited(session: &Session) {
    exited_unreaped(fixture_pid(session));
}

/// Waits until the session's socket is gone, while no hello finds it
/// `terminating`, as every hello does during a hang-up's five-second grace.
fn gone_with_no_hang_up(session: &Session) {
    give_up::wait_for("the session's end", || {
        assert_ne!(lifecycle(session), Some(Lifecycle::Terminating), "hung up");
        (!session.socket.exists()).then_some(())
    });
}

/// The lifecycle the session advertises, or none once it no longer answers.
fn lifecycle(session: &Session) -> Option<Lifecycle> {
    let mut probe = UnixStream::connect(&session.socket).ok()?;
    probe.write_all(&crate::hello_bytes()).ok()?;
    let reply = read_frame(&mut probe).ok()?;
    let extensions = HelloExtensions::from_body(reply.body());
    Some(extensions.state.valid().unwrap().lifecycle())
}

/// Waits until the daemon knows the command ended with `result`: a passive
/// monitor connection's Initial metadata reports it. Each monitor that
/// finds no result yet leaves at once.
fn result_known(session: &Session, result: &CommandResult) {
    climon2_test_term::give_up::until(|gave_up| {
        let mut stream = peer(session);
        request(&mut stream, &open(1, &[], &[], Mode::Monitor));
        assert!(matches!(message(&mut stream), ServerMessage::Response(_)));
        let ServerMessage::InitialMetadata(metadata) = message(&mut stream) else {
            panic!("no Initial metadata after the Open response");
        };
        let mut known = metadata.command_result().cloned();
        request(
            &mut stream,
            &Leave {
                request_id: counter(2),
            },
        );
        // The result may become known after the Initial metadata, before
        // the Leave: its Command final then precedes the Leave's Response.
        let mut answer = message(&mut stream);
        if answer == command_final(result) {
            known = Some(result.clone());
            answer = message(&mut stream);
        }
        assert!(matches!(answer, ServerMessage::Response(_)), "{answer:?}");
        assert_closed(&mut stream);
        if let Some(known) = known {
            assert_eq!(&known, result);
            return Some(());
        }
        assert!(!gave_up, "the command's result stayed unknown");
        None
    })
}

/// COM-06 (Contract) and CTL-05 (Contract: Ready under the current
/// restoration).
/// #20 over revision 1: an exit after the controller's restoration reaches
/// it as its last bytes, then its Command final, while it still withholds
/// Ready, but the session lives on: its Ready is still answered as the
/// first under its authority, and only then does its control end with the
/// session and its stream close.
#[test]
fn the_session_ends_only_after_its_controller_confirms_ready() {
    let mut session = Session::start("early-after-restore");
    let mut attached = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
    fs::write(session.directory.path().join("finish-early"), b"").unwrap();
    assert_eq!(attached.next_after_display(), command_final(&exited(43)));
    assert_eq!(crate::count(&attached.display, b"early-final"), 1);
    attached.confirm_ready();
    attached.session_ended();
    session.finish();
}

/// #2229: a controller that left while it was behind on its output, and
/// reads none of it, does not hold the session: the command's exit ends it
/// at once. The session's clock stands still, so the five seconds after
/// which such a connection is lost never pass.
#[test]
fn a_controller_that_left_unread_output_does_not_hold_the_sessions_end() {
    let mut session = clocked("script");
    let mut attached = ready_attachment(&session, &[]);
    crate::script(&session, "long-titles 1 1000");
    attached.send(|request_id| Leave { request_id }.to_frame());
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Detached, 0, false)
    );
    crate::issue(&session, "exit");
    session.finish();
}

/// COM-06 (Contract: Command final follows the command's last output).
/// #20/#19 over revision 1: once the command's session leader exits 23, the
/// final drain ends at the end of its output or at its one-second cap,
/// whether a descendant holding the terminal stays idle or keeps writing,
/// or no descendant holds it any more. The leader's last bytes reach the
/// controller before its Command final, and no member of the command's
/// group survives the session. The drain runs on the daemon's timers
/// clock, standing still at 0 when the leader is reaped: an idle
/// descendant's drain is kept at 99 ms and ends by 101 ms (its 100 ms of
/// quiet began at 0 or 1); a writing one's ends at the cap; a released
/// terminal's output ends with the leader's, with the clock still at 0.
/// Where the leader's exit takes every handle on its terminal
/// ([`DESCENDANTS_KEEP_THE_TERMINAL`]), every drain ends that way.
#[test]
fn the_final_drain_is_bounded_and_leaves_no_descendants() {
    for mode in ["drain-idle", "drain-cap", "drain-released"] {
        let (mut session, clock) = crate::timed(mode);
        let mut attached = ready_attachment(&session, &[]);
        attached.typed(b"go\n");
        attached.until_displayed(b"leader-final", 1);
        if mode != "drain-released" && DESCENDANTS_KEEP_THE_TERMINAL {
            // Every byte of the leader's was read with the clock at 0, and
            // the drain began there.
            crate::kept_at(&session, &clock, "final drain", 0);
            // A turn at 1 reads the terminal before it checks the drain.
            crate::kept_at(&session, &clock, "final drain", 1);
            if mode == "drain-idle" {
                crate::kept_at(&session, &clock, "final drain", PTY_DRAIN_IDLE_LAST);
                clock.set(PTY_DRAIN_IDLE_LAST + 2);
            } else {
                clock.set(PTY_DRAIN_CAP.as_millis() as u64);
            }
        }
        attached.ended(&exited(23));
        assert_eq!(
            crate::count(&attached.display, b"leader-final"),
            1,
            "{mode}"
        );
        session.finish();
    }
}

/// Whether a descendant still holds the command's terminal once the
/// command, its session leader, exits. Linux hangs up only the foreground
/// group, so a descendant ignoring SIGHUP keeps writing and the final
/// drain runs to its idle end or its cap. macOS revokes every handle on a
/// session leader's controlling terminal when the leader exits (XNU
/// `proc_exit`: "revoke access to controlling terminal"), so the output
/// ends with the leader's and the drain with it, before the clock moves.
const DESCENDANTS_KEEP_THE_TERMINAL: bool = !cfg!(target_os = "macos");

/// How far the daemon's timers clock moves between two looks at the
/// command session's job groups.
const JOB_LOOK: u64 = 100;

/// The last millisecond of an idle descendant's drain that began at 0.
const PTY_DRAIN_IDLE_LAST: u64 = PTY_DRAIN_IDLE.as_millis() as u64 - 1;

/// How a revision-1 controller departs without Leave.
#[derive(Clone, Copy, Debug)]
enum Departure {
    /// Its stream ends.
    Closed,
    /// A body that is not JSON, holding text that must stay out of the log.
    InvalidJson,
    /// A hello repeated on its revision-1 stream.
    RepeatedHello,
    /// The daemon is asked to terminate (SIGTERM).
    Terminated,
    /// Input the command never reads, then its stream ends.
    UnreadInput,
}

impl Departure {
    /// Departs `attached` from `session` this way.
    fn depart(self, session: &Session, mut attached: Attached) {
        match self {
            Self::Closed => {}
            Self::InvalidJson => {
                let body = b"{\"untrusted secret\nvalue";
                fatal(&mut attached, &raw_frame(0x37, body), "invalid_json");
            }
            Self::RepeatedHello => {
                fatal(&mut attached, &crate::hello_bytes(), "unknown_message_type");
            }
            Self::Terminated => unsafe {
                libc::kill(session.pid as i32, libc::SIGTERM);
            },
            Self::UnreadInput => {
                let authority = attached.authority();
                for _ in 0..3 {
                    attached.send(|request_id| {
                        Input {
                            request_id,
                            authority,
                            payload: vec![b'x'; 65_535],
                        }
                        .to_frame()
                    });
                }
            }
        }
        drop(attached);
    }
}

/// Writes `bytes` on `attached`'s stream; after any Display the daemon
/// answers with a Fatal error `code`.
fn fatal(attached: &mut Attached, bytes: &[u8], code: &str) {
    attached.stream.write_all(bytes).unwrap();
    match attached.next_after_display() {
        ServerMessage::FatalError(wire::FatalError(error)) => {
            assert_eq!(error.code.as_str(), code);
        }
        other => panic!("expected Fatal error {code}, got {other:?}"),
    }
}

/// #19/#27 over revision 1, and HDL-01 (Contract, ordinary case): every way
/// the final revision-1 controller departs without Leave, its stream
/// closing, a connection-fatal error, the daemon's SIGTERM or input left
/// unread, is an unexpected departure of an ordinary session. The session
/// commits to terminating, hangs the command up, keeps it through the real
/// five-second grace (it ignores SIGHUP), then kills it and ends. Text the
/// peer sent never reaches the daemon log.
#[test]
fn every_unexpected_departure_hangs_up_then_kills_after_the_real_grace() {
    for departure in [
        Departure::Closed,
        Departure::InvalidJson,
        Departure::RepeatedHello,
        Departure::Terminated,
        Departure::UnreadInput,
    ] {
        let (mut session, clock) = crate::timed("ignore-hup");
        let attached = ready_attachment(&session, &[]);
        let pid = fixture_pid(&session);
        departure.depart(&session, attached);
        terminating(&session);
        crate::kept_at(&session, &clock, "hang-up grace", GRACE_LAST);
        assert!(
            process::start_time(pid).unwrap().is_some(),
            "{departure:?}: grace skipped"
        );
        // The command ran and was hung up, and never drained: no final
        // drain was checked at any reading.
        assert!(
            !crate::daemon_log(&session).contains("final drain kept"),
            "{departure:?}: a drain checked with none under way"
        );
        // The grace ends on its own once the clock reaches it.
        clock.set(GRACE_LAST + 1);
        session.finish();
        let log = session
            .directory
            .path()
            .join(format!("logs/{ID}/daemon.log"));
        assert!(
            !fs::read_to_string(log)
                .unwrap()
                .contains("untrusted secret")
        );
    }
}

/// COM-03 (Contract, Kill cases).
/// Section 6.2 over revision 1, unfinished token: the command's pending
/// `ESC [` does not hold a restoration, which completes, so the attachment
/// confirms Ready and leaves. A standalone Kill then ends the command,
/// and confirms it once the daemon cleaned up.
#[test]
fn an_unfinished_token_still_restores_and_a_kill_confirms_the_result() {
    let session = Session::start("partial");
    crate::wait_file(&session.directory.path().join("partial-ready"));
    let mut attached = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
    attached.confirm_ready();
    attached.leave();
    super::end_by_kill(session);
}

/// COM-03 (Contract, Kill cases).
/// Section 3.3 over revision 1: hanging up closes the command's terminal
/// without typing into it. A standalone Kill commits the termination while
/// ptrace records every write the daemon makes to the terminal's master
/// until it closes its last handle on it: there are none, so no newline or
/// end-of-file key reaches the command as if a client had typed it. The
/// command ignores SIGHUP, so SIGKILL ends it after the grace, and both the
/// Kill and the controller's Command final say so.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[test]
fn hanging_up_types_nothing_into_the_command_terminal() {
    let mut session = Session::start("ignore-hup");
    let mut attached = ready_attachment(&session, &[]);
    session.stand_timers();
    let mut killer = peer(&session);
    // The hang-up scans every process's procfs entry; each call stops here.
    let tracer = climon2_test_term::ptrace::Tracer::seize(session.pid);
    request(&mut killer, &kill(1, 1, &[]));
    let master = std::path::Path::new("/dev/ptmx");
    let (write, close) = (libc::SYS_write as u64, libc::SYS_close as u64);
    let mut typed = Vec::new();
    loop {
        let call = tracer.next_entry();
        if ![write, close].contains(&call.number)
            || tracer.descriptor(call.arguments[0]).as_deref() != Some(master)
        {
            continue;
        }
        if call.number == write {
            typed.push(tracer.memory(call.arguments[1], call.arguments[2]));
            continue;
        }
        tracer.finish_syscall();
        if !crate::holds(session.pid, master) {
            break;
        }
    }
    tracer.detach();
    assert!(
        typed.is_empty(),
        "hang-up typed {typed:?} into the terminal"
    );
    session.pass_grace();
    attached.ended(&signalled(9));
    assert_killed(&mut killer, &signalled(9));
    session.finish();
}

/// COM-03 (Contract, Kill cases) and INP-03 (Contract: an open paste).
/// Section 1.5 over revision 1: a Kill while the controller's application
/// paste is open queues the paste's closing bytes, which can no longer
/// reach the hung-up terminal; termination still completes, and the Kill
/// and the controller's Command final report the command's end by SIGHUP.
#[test]
fn a_kill_with_an_open_application_paste_still_terminates() {
    let mut session = Session::start("paste");
    let mut attached = ready_attachment(&session, &[]);
    attached.typed(b"\x1b[200~abc");
    let mut killer = committed_kill(&session);
    super::pass_grace_after_sighup(&session);
    assert_killed(&mut killer, &signalled(1));
    attached.ended(&signalled(1));
    session.finish();
}

/// COM-06 (Fault, through the `pty-write` test hook).
/// Section 6.2 over revision 1, authoritative failure: when the
/// controller's accepted Input cannot be written to the command's terminal,
/// the session fails. It hangs the command up, which SIGHUP ends, reports
/// that result to the controller as its Command final, releases its
/// presentation exactly, ends its control with the session, and cleans up.
#[test]
fn a_pty_write_failure_releases_then_ends_control_with_the_session() {
    let mut session = Session::configured("paste", |command, _| {
        command.env("CLIMON2_DAEMON_FAULT", "pty-write");
    });
    let mut attached = ready_attachment(&session, &[]);
    session.stand_timers();
    attached.typed(b"go\n");
    super::pass_grace_after_sighup(&session);
    assert_eq!(attached.next_after_display(), command_final(&signalled(1)));
    let mark = attached.display.len();
    attached.session_ended();
    assert_eq!(attached.display[mark..], crate::release_at(3, 14));
    session.finish();
}

/// COM-03 (Contract, Kill cases) and COM-06 (Contract, known-final result).
/// Kill after an unreported exit, over revision 1: the command exits 43
/// before anything attaches, as passive Opens' Initial metadata shows once
/// the daemon knows it. A standalone Kill then still ends the session and
/// confirms that exit.
#[test]
fn a_kill_after_the_command_exited_confirms_its_result() {
    let mut session = Session::start("early");
    result_known(&session, &exited(43));
    session.stand_timers();
    let mut killer = peer(&session);
    request(&mut killer, &kill(1, 1, &[]));
    session.pass_grace();
    assert_killed(&mut killer, &exited(43));
    session.finish();
}

/// Daemon lifecycle (#103), job-control cleanup; no matrix row.
/// #19/#27 over revision 1: on the command's natural exit, the shell's
/// HUP-ignoring background job, orphaned in the command's terminal session
/// once the shell (and so the terminal) is gone, is killed once the final
/// result is sent. The daemon records the job groups while the shell
/// lives, a look each time its timers clock has moved 100 ms on: the clock
/// stands still at 0 until the job has started, then moves to 100, and
/// two whole daemon turns go by before the shell is told to exit.
#[test]
fn natural_exit_kills_jobs_left_in_the_command_session() {
    let (mut session, timers) = crate::clocked_job_control_session();
    let mut attached = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
    attached.confirm_ready();
    attached.typed(crate::job("background", "&").as_bytes());
    let background = crate::job_pid(session.directory.path(), "background");
    timers.set(JOB_LOOK);
    // A turn reads the timers clock before the status clock that `advance`
    // waits on, so the first turn may still have read 0; the second looks
    // at 100.
    advance(&session, 1);
    advance(&session, 2);
    attached.typed(b"exit\n");
    if DESCENDANTS_KEEP_THE_TERMINAL {
        // The job still holds the terminal, so the drain ends at its cap.
        crate::kept_at(&session, &timers, "final drain", JOB_LOOK);
        timers.set(JOB_LOOK + PTY_DRAIN_CAP.as_millis() as u64);
    }
    attached.ended(&exited(0));
    session.finish();
    let gone = crate::wait_gone(background);
    if !gone {
        unsafe { libc::kill(background as i32, libc::SIGKILL) };
    }
    assert!(gone, "background job survived natural exit");
}

/// Daemon lifecycle (#103), job-control cleanup; no matrix row.
/// #19/#27 (owner decision) over revision 1: the loss of the final
/// controller hangs up, waits the real grace, then kills every process
/// still in the command's terminal session, across job-control process
/// groups. A process that started its own session is not part of it and
/// survives. The jobs ignore SIGHUP, so only the daemon's end-of-grace kill
/// ends them: they are gone by the time the daemon exits. How long that
/// kill takes after the grace is host load, not policy, so the daemon's
/// exit is bounded only by `FINISH_BOUND`;
/// `every_unexpected_departure_hangs_up_then_kills_after_the_real_grace`
/// bounds the grace itself.
#[test]
fn losing_the_controller_kills_every_job_of_the_command_session_but_not_new_sessions() {
    let (mut session, clock) = crate::timed_job_control_session();
    let mut attached = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
    attached.confirm_ready();
    let script = crate::job("background", "&")
        + &crate::job("daemonize", "&")
        + &crate::job("foreground", "");
    attached.typed(script.as_bytes());
    let home = session.directory.path().to_path_buf();
    let foreground = crate::job_pid(&home, "foreground");
    let background = crate::job_pid(&home, "background");
    let outsider = crate::job_pid(&home, "outsider");
    let shell = unsafe { libc::getsid(foreground as i32) };
    for pid in [foreground, background] {
        assert_eq!(
            unsafe { libc::getsid(pid as i32) },
            shell,
            "{pid} left the session"
        );
        assert_eq!(
            unsafe { libc::getpgid(pid as i32) },
            pid as i32,
            "{pid} is not its own job"
        );
    }
    assert_eq!(unsafe { libc::getsid(outsider as i32) }, outsider as i32);
    drop(attached);
    terminating(&session);
    crate::kept_at(&session, &clock, "hang-up grace", GRACE_LAST);
    assert!(
        process::start_time(foreground).unwrap().is_some(),
        "grace skipped"
    );
    clock.set(GRACE_LAST + 1);
    session.finish();
    let survivors = [("foreground", foreground), ("background", background)]
        .into_iter()
        .filter(|(_, pid)| process::start_time(*pid).unwrap().is_some())
        .collect::<Vec<_>>();
    let outsider_alive = process::start_time(outsider).unwrap().is_some();
    for (_, pid) in &survivors {
        unsafe { libc::kill(*pid as i32, libc::SIGKILL) };
    }
    unsafe { libc::kill(outsider as i32, libc::SIGKILL) };
    assert!(survivors.is_empty(), "session jobs survived: {survivors:?}");
    assert!(outsider_alive, "a process in its own session was killed");
}
