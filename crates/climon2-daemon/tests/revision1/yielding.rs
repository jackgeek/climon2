//! Yield and Retake (`yield-v1`, ADR 0019, #1308): a monitor gives up a
//! session it stops showing and stays connected, control goes back to an
//! attachment and never to a registration, and the monitor takes the
//! session back only if nobody has controlled it since.
use super::{
    assert_closed, assert_killed, assert_rejected, committed_kill, counter, exited,
    interactive::{Attached, end_through_attachment, geometry, ready_attachment, rejected},
    kill, leave,
    limits::{LAST, ids, issued},
    message, open, peer, request, signalled, title_changed,
};
use crate::Session;
use climon2_core::{
    hello::Lifecycle,
    wire::{
        Acquire, ControlRecord, Family, GrantReason, Mode, Outcome, Response, Retake,
        RevocationReason, ServerMessage, Success, Yield,
    },
};
use std::os::unix::net::UnixStream;

const YIELD: &[&str] = &["yield-v1"];

/// A monitor-mode Open with request 1 on a new connection: the families
/// it selected, sorted, and the connection, past its Initial metadata.
fn opened(session: &Session, required: &[&str], optional: &[&str]) -> (UnixStream, Vec<String>) {
    let mut stream = peer(session);
    request(&mut stream, &open(1, required, optional, Mode::Monitor));
    let response = message(&mut stream);
    let ServerMessage::Response(Response {
        outcome:
            Outcome::Ok(Success::Opened {
                selected_capabilities,
                ..
            }),
        ..
    }) = response
    else {
        panic!("not opened: {response:?}");
    };
    let metadata = message(&mut stream);
    assert!(
        matches!(metadata, ServerMessage::InitialMetadata(_)),
        "{metadata:?}"
    );
    let mut selected = selected_capabilities.tokens().to_vec();
    selected.sort();
    (stream, selected)
}

/// Whether the session's hello advertises `family`.
fn offers(session: &Session, family: Family) -> bool {
    let advertised = crate::advertised(session).daemon_wire_v1;
    advertised.valid().unwrap().supports(family)
}

/// A passive monitor connection whose Open selected `yield-v1`.
pub(super) fn yielding(session: &Session) -> Attached {
    let (stream, selected) = opened(session, YIELD, &[]);
    assert_eq!(selected, YIELD);
    Attached::passive(stream)
}

/// Yield by `monitor`: everything it causes on this connection, a
/// controller's release as Display, precedes its Response.
fn yields(monitor: &mut Attached) -> Outcome {
    monitor.send(|request_id| Yield { request_id }.to_frame());
    monitor.response()
}

/// An accepted Yield by an attachment. It is then a passive monitor
/// connection: any later Display fails the test.
pub(super) fn yielded(monitor: &mut Attached) {
    let changed = Success::Yielded { changed: true };
    assert_eq!(yields(monitor), Outcome::Ok(changed));
    monitor.controlling = false;
}

/// A Yield that changes nothing: its Response is the next record.
pub(super) fn yields_nothing(monitor: &mut Attached) {
    let unchanged = Success::Yielded { changed: false };
    assert_eq!(yields(monitor), Outcome::Ok(unchanged));
}

fn retakes(monitor: &mut Attached, period: u64) -> Outcome {
    let period = counter(period);
    monitor.send(|request_id| Retake { request_id, period }.to_frame());
    monitor.response()
}

/// A Retake of `period` declined: its Response is the next record.
fn declined(monitor: &mut Attached, period: u64) {
    let declined = Success::RetakeDeclined {};
    assert_eq!(retakes(monitor, period), Outcome::Ok(declined));
}

/// A Retake of `period` granted: Control granted (`retake`) at the
/// session's geometry and its Restoration begin precede the success, which
/// names the new authority, and the restoration follows it.
fn retaken(monitor: &mut Attached, period: u64) {
    let period = counter(period);
    monitor.send(|request_id| Retake { request_id, period }.to_frame());
    monitor.grant(GrantReason::Retake, geometry(91, 37));
    let authority = monitor.authority();
    let retaken = Success::Retaken {
        period: authority.period,
        restoration_id: authority.restoration_id,
    };
    assert_eq!(monitor.response(), Outcome::Ok(retaken));
    monitor.completed();
}

/// CTL-06 (Contract, hand-back and no promotion): a monitor's Yield ends
/// its attachment and keeps its connection. A yielding controller hands
/// control back to the most recently controlling remaining attachment
/// (`hand_back`), and no registration is promoted, the older one included.
/// The yielded connection is a passive monitor connection again: it
/// receives no Display, a request that needs an attachment is
/// `not_attached`, and a second Yield changes nothing. As the newest
/// registration it is the one a later Leave of the final attachment
/// promotes. When it yields that control with no attachment left, nobody is
/// promoted: the session runs on detached, with no controller, and the
/// older registration never received a record.
#[test]
fn a_yield_hands_control_back_and_promotes_nobody() {
    let mut session = Session::start("lines");
    let mut first = ready_attachment(&session, &[]);
    let (mut older, _) = super::monitor(&session, &[]);
    let mut shown = yielding(&session);
    shown.acquire(geometry(91, 37));
    first.revoked(RevocationReason::Takeover);
    shown.confirm_ready();
    shown.typed(b"shown\n");
    crate::wait_line(&session, "shown 91x37");

    yielded(&mut shown);
    first.granted(GrantReason::HandBack, geometry(91, 37));
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Attached, 1, true)
    );
    first.confirm_ready();
    first.typed(b"first\n");
    crate::wait_line(&session, "first 91x37");
    rejected(shown.input(b"late\n"), "not_attached");
    yields_nothing(&mut shown);

    first.leave();
    shown.granted(GrantReason::Successor, geometry(91, 37));
    shown.confirm_ready();
    shown.typed(b"again\n");
    crate::wait_line(&session, "again 91x37");
    yielded(&mut shown);
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Detached, 0, false)
    );
    yields_nothing(&mut shown);
    leave(&mut older, 2);

    end_through_attachment(&mut session, b"end\n", &exited(0));
    let lines = std::fs::read_to_string(session.directory.path().join("lines")).unwrap();
    assert_eq!(lines, "shown 91x37\nfirst 91x37\nagain 91x37\n");
}

/// CTL-06 (Contract, a non-controlling attachment): a monitor whose control
/// another client took yields its attachment alone. The controller keeps
/// its control and receives nothing, and the session counts one attachment
/// fewer. The yielded connection's later Leave ends a registration, not an
/// attachment (`attachment_detached: false`).
#[test]
fn a_yield_without_control_ends_only_the_attachment() {
    let mut session = Session::start("lines");
    let mut shown = yielding(&session);
    shown.acquire(geometry(91, 37));
    shown.confirm_ready();
    let mut other = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
    shown.revoked(RevocationReason::Takeover);
    other.confirm_ready();
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Attached, 2, true)
    );

    yielded(&mut shown);
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Attached, 1, true)
    );
    rejected(shown.input(b"late\n"), "not_attached");
    let left = shown.request + 1;
    leave(&mut shown.stream, left);
    other.typed(b"end\n");
    other.ended(&exited(0));
    session.finish();
}

/// CTL-06 (Contract, no attachment left), with HDL-01 for the kept
/// session: when the only attachment yields, the session runs on with no
/// controller, ordinary or kept: the hello `state` reports it detached with
/// zero attachments. The command's later output reaches no connection as
/// Display (the daemon had read it, as the title after it shows, before it
/// answered the yielded connection's next request), and a registration is
/// not promoted. The loss of every monitor then ends neither session: a
/// later attachment still reaches the command.
#[test]
fn a_yield_with_no_attachment_left_leaves_the_session_running_without_a_controller() {
    for start in [Session::start, crate::kept] {
        let mut session = start("script");
        let (mut waiting, _) = super::monitor(&session, &["title-v1"]);
        let mut shown = yielding(&session);
        shown.acquire(geometry(91, 37));
        shown.confirm_ready();
        shown.until_displayed(b"fixture-ready", 1);

        yielded(&mut shown);
        assert_eq!(
            crate::advertised_state(&session),
            (Lifecycle::Detached, 0, false)
        );
        crate::script(&session, "text unseen");
        crate::script(&session, "title read");
        assert_eq!(title_changed(&mut waiting).as_deref(), Some("read"));
        yields_nothing(&mut shown);
        drop(shown);
        leave(&mut waiting, 2);
        assert_eq!(
            crate::advertised_state(&session),
            (Lifecycle::Detached, 0, false)
        );

        let mut last = Attached::open(&session, geometry(91, 37), &[], geometry(91, 37));
        last.confirm_ready();
        assert_eq!(crate::count(&last.display, b"unseen"), 1);
        crate::issue(&session, "exit 3");
        last.ended(&exited(3));
        session.finish();
    }
}

/// CTL-07 (Contract, granted and declined): a Retake names the control
/// period the monitor last held. While nobody has controlled the session
/// since, it is granted at once: Control granted (`retake`) under a new
/// period, its restoration, and a success naming the new authority; the
/// monitor then controls the command. A Retake is declined, with no
/// record but its answer and nothing changed, while the session has a
/// controller (the requester included), once another client has controlled
/// the session since that period, even after that control ended too, and
/// for a period never issued. The client that controlled last is the one
/// whose Retake is granted. A declined monitor still takes control by its
/// own Acquire.
#[test]
fn a_retake_is_granted_only_while_nobody_has_controlled_the_session_since() {
    let mut session = Session::start("lines");
    let mut shown = yielding(&session);
    shown.acquire(geometry(91, 37));
    shown.confirm_ready();
    let held = shown.period;
    declined(&mut shown, held);
    shown.typed(b"one\n");
    crate::wait_line(&session, "one 91x37");
    yielded(&mut shown);

    declined(&mut shown, held + 7);
    retaken(&mut shown, held);
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Attached, 1, true)
    );
    shown.confirm_ready();
    shown.typed(b"two\n");
    crate::wait_line(&session, "two 91x37");
    let held = shown.period;
    yielded(&mut shown);

    let mut other = yielding(&session);
    other.acquire(geometry(91, 37));
    other.confirm_ready();
    declined(&mut shown, held);
    other.typed(b"other\n");
    crate::wait_line(&session, "other 91x37");
    let later = other.period;
    yielded(&mut other);
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Detached, 0, false)
    );
    declined(&mut shown, held);
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Detached, 0, false)
    );
    retaken(&mut other, later);
    other.confirm_ready();
    declined(&mut shown, later);
    declined(&mut shown, other.period);

    shown.acquire(geometry(91, 37));
    other.revoked(RevocationReason::Takeover);
    shown.confirm_ready();
    other.leave();
    shown.typed(b"end\n");
    shown.ended(&exited(0));
    session.finish();
    let lines = std::fs::read_to_string(session.directory.path().join("lines")).unwrap();
    assert_eq!(lines, "one 91x37\ntwo 91x37\nother 91x37\n");
}

/// CTL-06 and CTL-07 (Contract, committed termination): once a Kill has
/// committed the session to end, Yield and Retake are `session_terminating`
/// without effects. The controller that asked to yield is still the
/// controller: its control ends with the session.
#[test]
fn committed_termination_refuses_a_yield_and_a_retake() {
    let mut session = Session::start("ignore-hup");
    let mut shown = yielding(&session);
    shown.acquire(geometry(91, 37));
    shown.confirm_ready();
    let mut passive = yielding(&session);
    let mut killer = committed_kill(&session);
    rejected(yields(&mut shown), "session_terminating");
    rejected(retakes(&mut passive, 1), "session_terminating");
    rejected(yields(&mut passive), "session_terminating");
    let killed = signalled(9);
    session.pass_grace();
    shown.ended(&killed);
    assert_eq!(passive.next_after_display(), super::command_final(&killed));
    passive.closed();
    assert_killed(&mut killer, &killed);
    session.finish();
}

/// CTL-07 and LIM-05 (Contract and Fault, through the
/// `CLIMON2_DAEMON_ISSUED` test hook): a Retake that would be granted needs
/// a new control period. Once the session has issued its last, the Retake
/// is refused with `resource_limit` without effects, while one naming an
/// earlier period is declined as ever. No identifier wraps or is reused.
#[test]
fn a_retake_is_refused_once_the_last_control_period_is_issued() {
    let session = issued(LAST - 1, LAST - 1);
    let mut shown = yielding(&session);
    shown.acquire(geometry(91, 37));
    assert_eq!(shown.authority(), ids(LAST, LAST));
    shown.confirm_ready();
    yielded(&mut shown);
    declined(&mut shown, LAST - 1);
    rejected(retakes(&mut shown, LAST), "resource_limit");
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Detached, 0, false)
    );
    shown.send(|request_id| Acquire { request_id }.to_frame());
    rejected(shown.response(), "resource_limit");
    super::end_by_kill(session);
}

/// COM-01 (Contract, `yield-v1` selection): the hello advertises
/// `yield-v1`, and only a monitor-mode Open selects it. An interactive Open
/// that asks for it as optional is served without it, and one that requires
/// it is rejected with `unsupported_capability`, as is a standalone Kill
/// requiring it. Yield and Retake are `unsupported_capability` without
/// effects on a connection that did not select the family, a controller's
/// and a registration's alike, and on one that opened nothing; each stream
/// goes on.
#[test]
fn yield_and_retake_need_the_family_a_monitor_open_selected() {
    let mut session = Session::start("lines");
    assert!(offers(&session, Family::YieldV1));

    let mut unopened = peer(&session);
    let request_id = counter(1);
    request(&mut unopened, &Yield { request_id });
    assert_rejected(&mut unopened, 1, "unsupported_capability");
    let (request_id, period) = (counter(2), counter(1));
    request(&mut unopened, &Retake { request_id, period });
    assert_rejected(&mut unopened, 2, "unsupported_capability");

    let host = Mode::Interactive(geometry(91, 37));
    let mut requiring = peer(&session);
    request(&mut requiring, &open(1, YIELD, &[], host));
    assert_rejected(&mut requiring, 1, "unsupported_capability");
    assert_closed(&mut requiring);
    let mut killer = peer(&session);
    request(&mut killer, &kill(1, 1, YIELD));
    assert_rejected(&mut killer, 1, "unsupported_capability");

    let mut controller = Attached::open(&session, geometry(91, 37), YIELD, geometry(91, 37));
    assert_eq!(controller.selected, Vec::<String>::new());
    controller.confirm_ready();
    let mut watching = Attached::registered(&session);
    for attached in [&mut controller, &mut watching] {
        rejected(yields(attached), "unsupported_capability");
        rejected(retakes(attached, 1), "unsupported_capability");
    }
    assert_eq!(
        crate::advertised_state(&session),
        (Lifecycle::Attached, 1, true)
    );
    let (_, selected) = opened(&session, &[], &["title-v1", "yield-v1"]);
    assert_eq!(selected, ["title-v1", "yield-v1"]);

    controller.typed(b"end\n");
    controller.ended(&exited(0));
    session.finish();
}

/// COM-01 (Contract, a session daemon without `yield-v1`, through the
/// `CLIMON2_DAEMON_WITHHOLD` test hook): a daemon that does not offer the
/// family behaves as before it existed. Its hello does not advertise it, a
/// monitor Open that asks for it as optional is served without it, and one
/// that requires it is rejected. Yield and Retake are
/// `unsupported_capability`. A monitor that took control keeps it, and
/// succession is unchanged: its Leave hands control back, and the final
/// attachment's Leave promotes the registration.
#[test]
fn a_session_daemon_without_the_family_behaves_as_before() {
    let mut session = Session::configured("lines", |command, _| {
        command.env("CLIMON2_DAEMON_WITHHOLD", "yield-v1");
    });
    assert!(!offers(&session, Family::YieldV1));
    assert!(offers(&session, Family::AnnotationsV1));

    let mut requiring = peer(&session);
    request(&mut requiring, &open(1, YIELD, &[], Mode::Monitor));
    assert_rejected(&mut requiring, 1, "unsupported_capability");
    assert_closed(&mut requiring);

    let mut first = ready_attachment(&session, &[]);
    let (stream, selected) = opened(&session, &[], &["title-v1", "yield-v1"]);
    assert_eq!(selected, ["title-v1"]);
    let mut shown = Attached::passive(stream);
    shown.acquire(geometry(91, 37));
    first.revoked(RevocationReason::Takeover);
    shown.confirm_ready();
    rejected(yields(&mut shown), "unsupported_capability");
    let held = shown.period;
    rejected(retakes(&mut shown, held), "unsupported_capability");
    shown.typed(b"kept\n");
    crate::wait_line(&session, "kept 91x37");

    let mut watching = Attached::registered(&session);
    shown.leave();
    first.granted(GrantReason::HandBack, geometry(91, 37));
    first.confirm_ready();
    first.leave();
    watching.granted(GrantReason::Successor, geometry(91, 37));
    watching.confirm_ready();
    watching.typed(b"end\n");
    watching.ended(&exited(0));
    session.finish();
}
