//! What becomes of a controller's input as it falls behind the command's
//! output (#2114, step 1): what the session daemon does today, recorded
//! before anyone decides what it should do. The daemon's turn clock stands
//! still throughout, so its five seconds without progress never pass: only
//! the 16 MiB queue bound can end a connection here. The controller falls
//! behind by not reading at all, so no outcome depends on how fast the
//! machine runs.
use super::{
    clocked,
    interactive::{Attached, ready_attachment},
    limit,
    succession::{held_pass, recorded},
};
use crate::Session;
use climon2_core::{
    hello::Lifecycle,
    wire::{self, Input, Outcome, ServerMessage},
};
use std::fs;

/// Has the fixture print `mib` MiB as its flood number `flood`.
fn floods(session: &Session, flood: usize, mib: usize) {
    let home = session.directory.path();
    let staged = home.join("flood.new");
    fs::write(&staged, mib.to_string()).unwrap();
    fs::rename(staged, home.join(format!("flood-{flood}"))).unwrap();
}

/// [`floods`], once the fixture has written it all: the daemon has read all
/// but what the terminal itself holds.
fn flooded(session: &Session, flood: usize, mib: usize) {
    floods(session, flood, mib);
    let written = format!("flooded-{flood}");
    crate::wait_file(&session.directory.path().join(written));
}

/// Sends `line` as Input under `attached`'s authority, and reads nothing.
fn types_unread(attached: &mut Attached, line: &[u8]) {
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

/// Every record left on a connection the daemon closed, whose end may meet
/// a frame part-way or be a reset.
fn left(attached: &mut Attached) -> Vec<ServerMessage> {
    let mut records = Vec::new();
    while let Ok(Some(frame)) = wire::read_frame(&mut attached.stream, limit()) {
        records.push(ServerMessage::from_frame(&frame).unwrap());
    }
    records
}

fn answers(records: &[ServerMessage]) -> usize {
    let answer = |record: &&ServerMessage| matches!(record, ServerMessage::Response(_));
    records.iter().filter(answer).count()
}

/// A controller that has read none of 12 MiB of output, within its bound,
/// is still the controller, and what it types still reaches the command:
/// being behind loses no key by itself.
#[test]
fn a_controller_behind_within_its_bound_still_delivers_its_keys() {
    let session = clocked("behind");
    let mut attached = ready_attachment(&session, &[]);
    flooded(&session, 1, 12);
    types_unread(&mut attached, b"typed\n");
    crate::wait_line(&session, "typed 91x37");
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Attached, 1, true)
    );
    let answer = attached.response();
    assert!(matches!(answer, Outcome::Ok(_)), "{answer:?}");
    attached.leave();
    super::end_by_kill(session);
}

/// A kept session's controller types while the daemon has yet to read its
/// connection (the `CLIMON2_DAEMON_HOLD` hook), and the output then passes
/// the 16 MiB bound: the daemon closes the connection with the key unread
/// in it. The key never reaches the command, nothing answers it, and no
/// Fatal error says why the stream ended. The session runs on.
#[test]
fn a_key_unread_as_the_bound_is_passed_goes_with_its_connection() {
    let mut hold = None;
    let session = Session::configured("behind", |command, home| {
        super::stand_status_clock(command, home);
        crate::keep(command);
        hold = Some(home.join("hold"));
        command.env("CLIMON2_DAEMON_HOLD", home.join("hold"));
    });
    let hold = hold.unwrap();
    let mut attached = ready_attachment(&session, &[]);
    fs::write(&hold, b"").unwrap();
    held_pass(&hold.with_extension("held"));
    types_unread(&mut attached, b"lost\n");
    flooded(&session, 1, 17);
    fs::remove_file(&hold).unwrap();

    let records = left(&mut attached);
    assert_eq!(answers(&records), 0);
    let display = |record: &ServerMessage| matches!(record, ServerMessage::Display(_));
    assert!(records.iter().all(display), "a record says why");
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Detached, 0, false)
    );
    let mut again = ready_attachment(&session, &[]);
    again.typed(b"after\n");
    crate::wait_line(&session, "after 91x37");
    assert_eq!(recorded(&session), "after 91x37\n");
    again.leave();
    super::end_by_kill(session);
}

/// An ordinary session whose only client falls more than 16 MiB behind
/// ends with it: the daemon counts the client as lost, and hangs the
/// command up.
#[test]
fn an_ordinary_session_ends_as_its_only_client_falls_past_the_bound() {
    let mut session = clocked("behind");
    let attached = ready_attachment(&session, &[]);
    session.stand_timers();
    floods(&session, 1, 17);
    session.pass_grace();
    session.finish();
    drop(attached);
}
