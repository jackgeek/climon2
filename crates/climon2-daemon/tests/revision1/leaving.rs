//! What a controller typed before it left on purpose, by Yield or Leave
//! (#2251): all the input the daemon accepted reaches the command, ahead of
//! the next controller's. A command that does not read holds the next
//! controller's input up for five seconds at most. The daemon's turn clock
//! stands still, and moves only where a test says so.
use super::{
    advance, assert_final_then_closed, clocked, encoded, end_by_kill, exited, hold, idle,
    interactive::{Attached, geometry},
    last_rest, release_at, turns,
    yielding::yielding,
};
use crate::Session;
use climon2_core::wire::{
    ControlRecord, Counter, Frame, Input, Leave, Outcome, RevocationReason, Success, Yield,
};
use climon2_test_term::give_up;
use std::{fs, io::Write};

/// More than a terminal holds for a command that does not read.
const MUCH: usize = 512 * 1024;

/// A monitor in control of `session`, ready.
fn controlling(session: &Session) -> Attached {
    let mut monitor = yielding(session);
    monitor.acquire(geometry(91, 37));
    monitor.confirm_ready();
    monitor
}

fn yields(request_id: Counter) -> Frame {
    Yield { request_id }.to_frame()
}

fn leaves(request_id: Counter) -> Frame {
    Leave { request_id }.to_frame()
}

/// Lets the command of a `reads-late` session read.
fn reads(session: &Session) {
    fs::write(session.directory.path().join("reads"), b"").unwrap();
}

/// What the command had read when it ended with status 0, for `last`, which
/// typed `END`.
fn read_in_all(mut session: Session, last: &mut Attached) -> Vec<u8> {
    last.ended(&exited(0));
    let read = fs::read(session.directory.path().join("pasted")).unwrap();
    session.finish();
    read
}

/// A paste too large for the terminal, and still open.
fn open_paste() -> Vec<u8> {
    [b"\x1b[200~".to_vec(), vec![b'p'; MUCH]].concat()
}

/// CTL-06 (Contract, input before a departure): the last keys and the departure reach the daemon in one read: it has
/// accepted the keys and written none of them when the controller leaves.
/// They reach the command, and the next controller's follow them.
#[test]
fn keys_typed_right_before_a_deliberate_departure_reach_the_command() {
    for departs in [yields, leaves] {
        let session = clocked("paste-record");
        let mut first = controlling(&session);
        hold(&session);
        let authority = first.authority();
        let request_id = first.next();
        let payload = b"last keys, ".to_vec();
        let typed = Input {
            request_id,
            authority,
            payload,
        };
        let departure = departs(first.next());
        let burst = [encoded(&typed.to_frame()), encoded(&departure)].concat();
        first.stream.write_all(&burst).unwrap();
        release_at(&session, 1);

        let mut next = controlling(&session);
        next.typed(b"next END");
        assert_eq!(read_in_all(session, &mut next), b"last keys, next END");
    }
}

/// A command that reads late gets all that was accepted, in order, however
/// long it takes while nobody else types. An application paste the
/// departure cut short is closed behind its last byte, and the next
/// controller's input, which waits less than five seconds, comes after it.
#[test]
fn a_command_that_reads_late_gets_all_that_was_accepted_before_a_departure() {
    let session = clocked("reads-late");
    let mut first = controlling(&session);
    first.typed(b"typed ");
    first.typed(&open_paste());
    first.typed(b"pasted last");
    first.send(yields);
    let yielded = Success::Yielded { changed: true };
    assert_eq!(first.response(), Outcome::Ok(yielded));

    let mut next = controlling(&session);
    advance(&session, 3_600_000);
    next.typed(b"next ");
    advance(&session, 3_604_999);
    next.typed(b"END");
    reads(&session);
    let read = read_in_all(session, &mut next);
    let expected = [
        b"typed ".to_vec(),
        open_paste(),
        b"pasted last\x1b[201~next END".to_vec(),
    ];
    assert!(read == expected.concat(), "{} bytes read", read.len());
}

/// A command that does not read keeps the next controller's input waiting
/// for five seconds and no longer: then the rest of what the one that left
/// had typed is dropped, and its open paste is closed.
#[test]
fn a_command_that_never_reads_holds_the_next_controller_up_for_five_seconds() {
    let session = clocked("reads-late");
    let mut first = controlling(&session);
    first.typed(&open_paste());
    first.leave();

    let mut next = controlling(&session);
    next.typed(b"next ");
    advance(&session, 5_000);
    next.typed(b"END");
    reads(&session);
    let read = read_in_all(session, &mut next);
    let paste = read
        .strip_suffix(b"\x1b[201~next END".as_slice())
        .expect("the paste closed, then the next controller's input");
    assert!(open_paste().starts_with(paste));
    assert!(paste.len() < MUCH, "{} bytes read", paste.len());
}

/// A takeover is no departure of the controller's own: what it typed and
/// the command has not taken is dropped at once, as ever. What the one that
/// left before it had typed stays.
#[test]
fn a_takeover_drops_only_the_input_of_the_controller_it_revokes() {
    let session = clocked("reads-late");
    let mut first = controlling(&session);
    first.typed(&open_paste());
    first.leave();
    let mut second = controlling(&session);
    second.typed(b"revoked");
    let mut third = controlling(&session);
    second.revoked(RevocationReason::Takeover);
    third.typed(b"END");
    reads(&session);
    let read = read_in_all(session, &mut third);
    let expected = [open_paste(), b"\x1b[201~END".to_vec()].concat();
    assert!(read == expected, "{} bytes read", read.len());
    assert_final_then_closed(&mut second.stream, &exited(0));
}

/// Moves the clock of `session` on from `ms`, a millisecond at a time, until
/// a step cost its daemon the one turn that read it, with a sleep behind it.
/// The time it then is.
fn asleep(session: &Session, mut ms: u64) -> u64 {
    advance(session, ms);
    let mut before = turns(session);
    give_up::wait_for("the daemon to sleep between turns", || {
        ms += 1;
        advance(session, ms);
        let after = turns(session);
        let one = after == (before.0 + 1, before.1 + 1);
        before = after;
        one.then_some(ms)
    })
}

/// #1461: input that was left and that the command does not read keeps no
/// daemon awake: with nobody attached, each step of the clock costs the one
/// turn that read it. The clocks then stand still, so only the terminal's
/// room can wake the daemon once the command reads, and all of the input
/// arrives.
#[test]
fn input_that_waits_for_the_command_leaves_the_daemon_asleep_until_it_reads() {
    let (session, timers) = idle::resting("reads-late");
    let mut first = controlling(&session);
    first.typed(&open_paste());
    first.typed(b"last");
    first.leave();
    let from = asleep(&session, 2);
    let (turned, slept) = turns(&session);
    for step in 1..=60 {
        timers.set(step * 250);
        advance(&session, from + step * 250);
        let expected = (turned + step, slept + step);
        assert_eq!(turns(&session), expected, "turns and sleeps by step {step}");
    }
    reads(&session);
    let expected = [open_paste(), b"last\x1b[201~".to_vec()].concat();
    let pasted = session.directory.path().join("pasted");
    let read = give_up::wait_for("the command to read all of it", || {
        let read = fs::read(&pasted).ok()?;
        (read.len() >= expected.len()).then_some(read)
    });
    assert!(read == expected, "{} bytes read", read.len());
    end_by_kill(session);
}

/// While the next controller's input waits behind it, the daemon sleeps too,
/// and no longer than until the five seconds are over. The status detector
/// is due too, once the user window of `next ` is over: 500 to 1,500 ms
/// after each of its samples, at random. The turn at 3,000 ms sets such a
/// time and the one at 4,501 ms is past it, so the next is after 5,000 ms.
#[test]
fn a_daemon_that_waits_for_the_command_sleeps_until_the_five_seconds_are_over() {
    let (session, _timers) = idle::resting("reads-late");
    let mut first = controlling(&session);
    first.typed(&open_paste());
    first.leave();
    let mut next = controlling(&session);
    let from = asleep(&session, 60_000);
    next.typed(b"next ");
    for waited in [1, 3_000, 4_501] {
        advance(&session, from + waited);
    }
    for (left, now) in [(499, 4_999), (1, 5_000)] {
        advance(&session, from + now);
        assert_eq!(last_rest(&session), left);
    }
    next.typed(b"END");
    reads(&session);
    let read = read_in_all(session, &mut next);
    assert!(read.ends_with(b"\x1b[201~next END"));
    assert!(read.len() < MUCH, "{} bytes read", read.len());
}
