//! A controller that falls behind the command's output (#2114, ADR 0027):
//! the output it is too late for is skipped, and once it caught up it is
//! restored again within its control period, on the same connection. The
//! daemon's turn clock stands still throughout, so its five seconds without
//! progress pass only where a test says so. The controller falls behind by
//! not reading at all, so no outcome depends on how fast the machine runs.
use super::{
    advance, assert_killed, clocked, command_final, exited,
    interactive::{Attached, geometry, ready_attachment},
    limit, message,
    succession::{held_pass, recorded},
    title_changed,
};
use crate::Session;
use climon2_core::{
    hello::Lifecycle,
    wire::{
        self, AuthorityIds, AuthorityResult, Input, Outcome, RestorationBegin, ServerMessage,
        Success,
    },
};
use climon2_test_term::give_up;
use std::{fs, num::NonZeroU32};

/// Has the fixture print `mib` MiB as its flood number `flood`, and waits
/// until it has written it all: the daemon has read all but what the
/// terminal itself holds.
pub(super) fn flooded(session: &Session, flood: usize, mib: usize) {
    let home = session.directory.path();
    let staged = home.join("flood.new");
    fs::write(&staged, mib.to_string()).unwrap();
    fs::rename(staged, home.join(format!("flood-{flood}"))).unwrap();
    crate::wait_file(&home.join(format!("flooded-{flood}")));
}

/// Sends `line` as Input under `attached`'s authority, and reads nothing.
pub(super) fn types_unread(attached: &mut Attached, line: &[u8]) {
    let authority = attached.authority();
    attached.send(|request_id| {
        Input {
            request_id,
            authority,
            payload: line.to_vec(),
        }
        .to_frame()
    });
}

pub(super) fn accepted(line: &[u8]) -> Outcome {
    let accepted_bytes = NonZeroU32::new(line.len() as u32).unwrap();
    Outcome::Ok(Success::InputAccepted { accepted_bytes })
}

/// Reads on to the redraw: every record before it but Display, in order.
/// It begins the period's next restoration, at the same geometry; the
/// authority it replaces is returned with them.
fn until_redrawn(attached: &mut Attached) -> (AuthorityIds, Vec<ServerMessage>) {
    let replaced = attached.authority();
    let mut before = Vec::new();
    loop {
        let record = attached.next_after_display();
        if let ServerMessage::RestorationBegin(begin) = record {
            attached.restoration += 1;
            let expected = RestorationBegin {
                authority: attached.authority(),
                geometry: geometry(91, 37),
                last_screen: false,
            };
            assert_eq!(begin, expected);
            attached.display.clear();
            return (replaced, before);
        }
        before.push(record);
    }
}

/// The redraw that began completes, and shows the output's end.
fn shows_the_end(attached: &mut Attached) {
    attached.completed();
    assert_eq!(crate::count(&attached.display, b"fixture-ready"), 1);
}

/// A controller that has read none of 12 MiB of output, within its bound,
/// is still the controller, and what it types still reaches the command;
/// it then gets every byte, with no redraw.
#[test]
fn a_controller_behind_within_its_bound_is_not_redrawn() {
    let session = clocked("behind");
    let mut attached = ready_attachment(&session, &[]);
    attached.display.clear();
    flooded(&session, 1, 12);
    types_unread(&mut attached, b"typed\n");
    crate::wait_line(&session, "typed 91x37");
    assert_eq!(attached.response(), accepted(b"typed\n"));
    attached.until_displayed(b"fixture-ready", 1);
    // The word `fixture` holds one more.
    assert_eq!(crate::count(&attached.display, b"x"), (12 << 20) + 1);
    attached.leave();
    super::end_by_kill(session);
}

/// An ordinary session's only client types while the daemon has yet to read
/// its connection (the `CLIMON2_DAEMON_HOLD` hook), and the output then
/// passes the 16 MiB bound. The session goes on, the client keeps its
/// control, and the key reaches the command once. The client reads the
/// output queued for it, then a new restoration in the same control period
/// that holds the end of the output. What it types during that one reaches
/// the command too, under the authority it was ready under or the new one.
#[test]
fn a_controller_past_its_bound_keeps_its_session_and_its_keys() {
    let mut hold = None;
    let session = Session::configured("behind", |command, home| {
        super::stand_status_clock(command, home);
        hold = Some(home.join("hold"));
        command.env("CLIMON2_DAEMON_HOLD", home.join("hold"));
    });
    let hold = hold.unwrap();
    let mut attached = ready_attachment(&session, &[]);
    fs::write(&hold, b"").unwrap();
    held_pass(&hold.with_extension("held"));
    types_unread(&mut attached, b"unread\n");
    flooded(&session, 1, 17);
    fs::remove_file(&hold).unwrap();
    crate::wait_line(&session, "unread 91x37");
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Attached, 1, true)
    );

    assert_eq!(attached.response(), accepted(b"unread\n"));
    let (replaced, before) = until_redrawn(&mut attached);
    assert_eq!(before, []);
    shows_the_end(&mut attached);
    assert_eq!(
        attached.input_as(replaced, b"during\n"),
        accepted(b"during\n")
    );
    assert_eq!(attached.input(b"early\n"), accepted(b"early\n"));
    attached.confirm_ready();
    attached.typed(b"after\n");
    crate::wait_line(&session, "after 91x37");
    let typed = "unread 91x37\nduring 91x37\nearly 91x37\nafter 91x37\n";
    assert_eq!(recorded(&session), typed);
    attached.leave();
    super::end_by_kill(session);
}

/// Only screen output is skipped: every title set in the output reaches the
/// controller that fell behind, in order, and a passive monitor meanwhile
/// gets them without waiting for it.
#[test]
fn records_other_than_output_are_all_delivered_to_a_controller_behind() {
    const MIB: usize = 20;
    let session = clocked("behind");
    let mut attached = ready_attachment(&session, &["title-v1"]);
    let (mut watching, _) = super::monitor(&session, &["title-v1"]);
    flooded(&session, 1, MIB);
    let titles: Vec<_> = (1..=MIB).map(|mib| format!("flood-1-{mib}")).collect();
    let watched: Vec<_> = (0..MIB)
        .map(|_| title_changed(&mut watching).unwrap())
        .collect();
    assert_eq!(watched, titles);
    let (_, before) = until_redrawn(&mut attached);
    let received: Vec<_> = before
        .into_iter()
        .map(|record| match record {
            ServerMessage::TitleChanged(changed) => changed.title.unwrap(),
            other => panic!("expected Title changed, got {other:?}"),
        })
        .collect();
    assert_eq!(received, titles);
    shows_the_end(&mut attached);
    attached.confirm_ready();
    super::leave(&mut watching, 2);
    attached.leave();
    super::end_by_kill(session);
}

/// Output without end: a controller that falls behind again while it is
/// redrawn still gets that redraw whole, and no other before it confirmed
/// it, so each one is shown. Its keys go on between them, whichever of the
/// two they name.
#[test]
fn a_controller_behind_again_is_redrawn_only_after_it_confirmed_the_last() {
    let session = clocked("behind");
    let mut attached = ready_attachment(&session, &[]);
    flooded(&session, 1, 17);
    until_redrawn(&mut attached);
    flooded(&session, 2, 40);
    attached.completed();
    let shown = attached.authority();
    attached.confirm_ready();
    let (replaced, before) = until_redrawn(&mut attached);
    assert_eq!((replaced, before), (shown, vec![]));
    // Whole first: its end and the Response to a key come in either order.
    shows_the_end(&mut attached);
    assert_eq!(attached.input_as(shown, b"typed\n"), accepted(b"typed\n"));
    attached.confirm_ready();
    crate::wait_line(&session, "typed 91x37");
    attached.leave();
    super::end_by_kill(session);
}

/// The command ends while its controller is behind: the controller still
/// gets the end of its output, before its Command final.
#[test]
fn a_controller_behind_gets_the_end_of_the_output_before_command_final() {
    let mut session = clocked("behind");
    let mut attached = ready_attachment(&session, &[]);
    flooded(&session, 1, 17);
    types_unread(&mut attached, b"end\n");
    assert_eq!(attached.response(), accepted(b"end\n"));
    until_redrawn(&mut attached);
    shows_the_end(&mut attached);
    assert_eq!(message(&mut attached.stream), command_final(&exited(0)));
    let authority = attached.authority();
    let ready = Success::Ready(AuthorityResult {
        changed: true,
        authority,
    });
    assert_eq!(attached.ready(), Outcome::Ok(ready));
    attached.session_ended();
    session.finish();
}

/// A Kill of a session whose command has ended while its controller, behind,
/// reads nothing: nothing redraws a controller of a session that is
/// terminating, so the Kill is not held up for it.
#[test]
fn a_kill_is_not_held_up_by_a_controller_behind() {
    let mut session = clocked("behind");
    let mut attached = ready_attachment(&session, &[]);
    flooded(&session, 1, 17);
    let pid = super::fixture_pid(&session);
    types_unread(&mut attached, b"end\n");
    // Gone once the daemon reaped it: the kill meets a command that ended.
    give_up::wait_for("the command to be reaped", || {
        let started = climon2_platform::process::start_time(pid).unwrap();
        started.is_none().then_some(())
    });
    let mut killer = super::committed_kill(&session);
    session.pass_grace();
    assert_killed(&mut killer, &exited(0));
    drop(attached);
    session.finish();
}

/// A controller that reads nothing at all is still lost once five seconds
/// pass without progress, not a millisecond sooner, however far behind the
/// output it is.
#[test]
fn a_controller_behind_that_reads_nothing_is_lost_after_five_seconds() {
    let session = Session::configured("behind", |command, home| {
        super::stand_status_clock(command, home);
        crate::keep(command);
    });
    let mut attached = ready_attachment(&session, &[]);
    flooded(&session, 1, 17);
    advance(&session, 4_999);
    let controlled = (Lifecycle::Attached, 1, true);
    assert_eq!(crate::advertised_state(&session), controlled);
    advance(&session, 5_000);
    let free = (Lifecycle::Detached, 0, false);
    assert_eq!(crate::advertised_state(&session), free);
    // Its stream ends, maybe within a frame, with nothing but output.
    while let Ok(Some(frame)) = wire::read_frame(&mut attached.stream, limit()) {
        let record = ServerMessage::from_frame(&frame).unwrap();
        assert!(matches!(record, ServerMessage::Display(_)), "{record:?}");
    }
    super::end_by_kill(session);
}
