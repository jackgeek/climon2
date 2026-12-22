//! The last screen (#1913): a session that ends while a monitor has
//! yielded it sends that monitor its final screen and history once, marked
//! as the last screen, before its Command final. Nobody else receives it,
//! and it comes with no control.
use super::{
    assert_closed, command_final, counter, exited,
    interactive::{Attached, geometry},
    message, title_changed,
    yielding::{yielded, yielding, yields_nothing},
};
use crate::Session;
use climon2_core::wire::{AuthorityIds, RestorationBegin, RestorationComplete, ServerMessage};

/// The last screen `monitor` receives next, whole: its beginning, marked
/// and under a new restoration of `period`, which `monitor` yielded, its
/// Display payloads, and its completion. Returns the payloads' bytes.
fn last_screen(monitor: &mut Attached, period: u64) -> Vec<u8> {
    let ServerMessage::RestorationBegin(begin) = message(&mut monitor.stream) else {
        panic!("no last screen");
    };
    let authority = begin.authority;
    let expected = RestorationBegin {
        authority: AuthorityIds {
            period: counter(period),
            restoration_id: authority.restoration_id,
        },
        geometry: geometry(91, 37),
        last_screen: true,
    };
    assert_eq!(begin, expected);
    assert!(authority.restoration_id.get() > monitor.restoration);
    let mut bytes = Vec::new();
    loop {
        match message(&mut monitor.stream) {
            ServerMessage::Display(display) => {
                assert_eq!(display.authority, authority);
                assert!((1..=65_535).contains(&display.payload.len()));
                bytes.extend(display.payload);
            }
            other => {
                let complete = RestorationComplete { authority };
                assert_eq!(other, ServerMessage::RestorationComplete(complete));
                return bytes;
            }
        }
    }
}

/// CTL-09 (Contract): a monitor yields a session nobody else controls.
/// While the session runs it receives none of its output: its next
/// record is its own request's answer. When the command ends, it receives
/// the last screen, with what the command printed meanwhile, then the
/// Command final. A passive monitor connection that never controlled the
/// session receives the Command final alone. Both streams then close.
#[test]
fn a_session_that_ends_while_yielded_sends_its_last_screen_to_who_yielded_it() {
    let mut session = Session::start("script");
    let (mut waiting, _) = super::monitor(&session, &["title-v1", "yield-v1"]);
    let mut shown = yielding(&session);
    shown.acquire(geometry(91, 37));
    shown.confirm_ready();
    shown.until_displayed(b"fixture-ready", 1);
    let held = shown.period;
    yielded(&mut shown);

    crate::script(&session, "text unseen");
    crate::script(&session, "title read");
    assert_eq!(title_changed(&mut waiting).as_deref(), Some("read"));
    yields_nothing(&mut shown);

    crate::issue(&session, "exit 3");
    let screen = last_screen(&mut shown, held);
    assert_eq!(crate::count(&screen, b"fixture-ready"), 1);
    assert_eq!(crate::count(&screen, b"unseen"), 1);
    assert_eq!(message(&mut shown.stream), command_final(&exited(3)));
    assert_closed(&mut shown.stream);
    assert_eq!(message(&mut waiting), command_final(&exited(3)));
    assert_closed(&mut waiting);
    session.finish();
}

/// CTL-09 (Contract): once another client has controlled the session
/// since a monitor yielded it, that monitor receives no last screen: the
/// Command final is its next record. The client that controlled the
/// session last, and yielded it, receives the last screen.
#[test]
fn a_monitor_whose_yielded_session_was_controlled_since_receives_no_last_screen() {
    let mut session = Session::start("script");
    let mut first = yielding(&session);
    first.acquire(geometry(91, 37));
    first.confirm_ready();
    yielded(&mut first);
    let mut second = yielding(&session);
    second.acquire(geometry(91, 37));
    second.confirm_ready();
    let held = second.period;
    yielded(&mut second);

    crate::issue(&session, "exit");
    let screen = last_screen(&mut second, held);
    assert_eq!(crate::count(&screen, b"fixture-ready"), 1);
    assert_eq!(message(&mut second.stream), command_final(&exited(0)));
    assert_eq!(message(&mut first.stream), command_final(&exited(0)));
    session.finish();
}

/// CTL-09 (Contract): a session that ends while a client controls it
/// sends no last screen: a monitor that yielded it before receives the
/// Command final alone, and the controller its output as before.
#[test]
fn a_session_that_ends_under_another_clients_control_sends_no_last_screen() {
    let mut session = Session::start("script");
    let mut yielder = yielding(&session);
    yielder.acquire(geometry(91, 37));
    yielder.confirm_ready();
    yielded(&mut yielder);
    let mut controller = yielding(&session);
    controller.acquire(geometry(91, 37));
    controller.confirm_ready();

    crate::issue(&session, "exit");
    assert_eq!(message(&mut yielder.stream), command_final(&exited(0)));
    controller.ended(&exited(0));
    session.finish();
}

/// #1913 (Contract, a reader that stopped): the monitor owed the last
/// screen reads nothing, and the screen with its history is more than its
/// socket takes. The Command final still reaches another connection, and
/// the session daemon ends.
#[test]
fn a_monitor_that_reads_nothing_delays_neither_the_end_nor_another_connection() {
    let mut session = Session::start("script");
    let (mut waiting, _) = super::monitor(&session, &[]);
    let mut stopped = yielding(&session);
    stopped.acquire(geometry(91, 37));
    stopped.confirm_ready();
    yielded(&mut stopped);
    crate::script(&session, "colors 4000");

    crate::issue(&session, "exit");
    assert_eq!(message(&mut waiting), command_final(&exited(0)));
    assert_closed(&mut waiting);
    session.finish();
    drop(stopped);
}

/// #1913 (Contract, the size bound): a session that keeps 40,000 rows of
/// history holds more than the last screen's bound of 8 MiB. It sends
/// none of it: the monitor that yielded it receives the Command final
/// alone.
#[test]
fn a_last_screen_over_its_bound_is_not_sent() {
    let mut session = Session::start("retain-40000");
    let mut shown = yielding(&session);
    shown.acquire(geometry(91, 37));
    shown.confirm_ready();
    yielded(&mut shown);
    crate::script(&session, "colors 30000");

    crate::issue(&session, "exit");
    assert_eq!(message(&mut shown.stream), command_final(&exited(0)));
    assert_closed(&mut shown.stream);
    session.finish();
}
