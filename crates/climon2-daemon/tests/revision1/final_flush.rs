//! A session that ends while a client still has much of its output to read
//! (#2136). The daemon's turn clock stands still, and the test moves its
//! timers clock, on which the final flush runs. The client is behind
//! because the test does not read, so no outcome depends on how fast the
//! machine runs.
use super::{
    behind::{accepted, flooded, types_unread},
    exited,
    interactive::{Attached, ready_attachment},
};
use crate::{Session, kept_at, timed_with};
use climon2_core::wire::{self, ServerMessage};
use climon2_test_term::hook_clock::StillClock;

const MIB: usize = 1 << 20;
/// The output waiting as the session ends: within what the daemon keeps
/// for one client, and far more than its socket holds.
const WAITING: usize = 12;

/// A session that ended with [`WAITING`] MiB of its output unread by its
/// controller, at 0 on the timers clock.
fn ended_unread() -> (Session, StillClock, Attached) {
    let (session, clock) = timed_with("behind", super::stand_status_clock);
    let mut attached = ready_attachment(&session, &[]);
    attached.display.clear();
    flooded(&session, 1, WAITING);
    types_unread(&mut attached, b"end\n");
    kept_at(&session, &clock, "final flush", 0);
    (session, clock, attached)
}

/// The rest of the output, then how the command ended and the session's
/// end.
fn learns_the_end(attached: &mut Attached) {
    assert_eq!(attached.response(), accepted(b"end\n"));
    attached.ended(&exited(0));
    // The word `fixture` holds one more.
    assert_eq!(crate::count(&attached.display, b"x"), WAITING * MIB + 1);
}

/// A client that reads within the second gets all of it.
#[test]
fn a_client_behind_as_the_session_ends_that_reads_in_time_gets_the_end() {
    let (mut session, clock, mut attached) = ended_unread();
    kept_at(&session, &clock, "final flush", 999);
    learns_the_end(&mut attached);
    session.finish();
}

/// A client that goes on reading gets the rest of the output and how the
/// command ended, however many seconds that takes it: each of these begins
/// a millisecond before the flush would end had it read nothing since.
#[test]
fn a_client_behind_as_the_session_ends_that_goes_on_reading_gets_the_end() {
    let (mut session, clock, mut attached) = ended_unread();
    for second in 1..=5 {
        kept_at(&session, &clock, "final flush", second * 999);
        // More than the socket holds, so the daemon wrote some of it at
        // this reading of its clock.
        let wanted = attached.display.len() + 2 * MIB;
        while attached.display.len() < wanted {
            match super::message(&mut attached.stream) {
                ServerMessage::Display(display) => attached.displayed(display),
                other => panic!("expected Display, got {other:?}"),
            }
        }
    }
    learns_the_end(&mut attached);
    session.finish();
}

/// #2136, #2224: a client that is far behind holds up only its own close:
/// one that has all it was sent reads the end of its stream at once, though
/// the flush goes on and no clock moves.
#[test]
fn a_client_behind_as_the_session_ends_holds_up_no_other_clients_end() {
    let (session, clock) = timed_with("behind", super::stand_status_clock);
    let mut attached = ready_attachment(&session, &[]);
    attached.display.clear();
    let (mut watching, _) = super::monitor(&session, &[]);
    flooded(&session, 1, WAITING);
    types_unread(&mut attached, b"end\n");
    kept_at(&session, &clock, "final flush", 0);
    super::assert_final_then_closed(&mut watching, &exited(0));
    learns_the_end(&mut attached);
    let mut session = session;
    session.finish();
}

/// A client that takes nothing holds the daemon up for one second, and not
/// a millisecond longer; it never learns how the command ended.
#[test]
fn a_client_that_reads_nothing_holds_an_ended_session_for_one_second() {
    let (mut session, clock, mut attached) = ended_unread();
    kept_at(&session, &clock, "final flush", 999);
    clock.set(1_000);
    session.finish();
    // Its stream ends, maybe within a frame, with nothing but output.
    while let Ok(Some(frame)) = wire::read_frame(&mut attached.stream, super::limit()) {
        let record = ServerMessage::from_frame(&frame).unwrap();
        assert!(matches!(record, ServerMessage::Display(_)), "{record:?}");
    }
}
