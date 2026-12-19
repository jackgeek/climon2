//! Answers to requests, and the focus, viewing and paste reports.
use super::*;

/// Acquiring lasts until the grant or Acquire's answer; a refusal is
/// shown as the error until the next selection or applied restoration.
#[test]
fn acquiring_ends_at_the_grant_or_the_answer_and_errors_are_shown() {
    let mut parser = Parser::new();
    let mut refused = Terminal::new(LIMITS);
    refused.acquire();
    refused.present(
        &mut parser,
        Presentation::Answered(Request::Acquire, Err("unsupported".into())),
    );
    assert_eq!(refused.control(), Control::NotControlling);
    assert_eq!(refused.error(), Some("unsupported"));
    refused.acquire();
    assert_eq!(refused.error(), None);
    refused.present(
        &mut parser,
        Presentation::Answered(Request::Acquire, Ok(())),
    );
    assert_eq!(refused.control(), Control::NotControlling);
    let mut resized = restored(b"x");
    resized.present(
        &mut parser,
        Presentation::Answered(
            Request::Resize(authority(2, 3), TerminalSize { cols: 5, rows: 5 }),
            Err("geometry".into()),
        ),
    );
    assert_eq!(resized.error(), Some("geometry"));
    resized.present(
        &mut parser,
        Presentation::Begin(authority(2, 4), geometry(10, 3)),
    );
    resized.present(&mut parser, Presentation::Complete);
    assert_eq!(resized.error(), None);
}

/// REC-02 (pure supplement): work refused as the connection closed is
/// shown while control lasts; a revocation keeps it, the end of the
/// connection drops it, leaving the row's diagnostic to say why.
#[test]
fn the_end_of_the_connection_ends_its_errors() {
    let mut parser = Parser::new();
    let mut terminal = restored(b"x");
    let closed = "closed: the instance accepts no more requests";
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Viewing(authority(2, 3), true), Err(closed.into())),
    );
    assert_eq!(terminal.error(), Some(closed));
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    assert_eq!(terminal.error(), Some(closed));
    terminal.present(&mut parser, Presentation::Ended);
    assert_eq!(terminal.error(), None);
}

/// SEL-07 and REC-02 (pure supplement): an Acquire the end of the
/// connection gave up, answered as refused after it because there was
/// no client left to submit it to, is the loss's symptom too and not
/// shown, so the row's diagnostic says why. One asked for after the end
/// and refused is shown, and so is one refused after a revocation alone.
#[test]
fn an_acquire_the_end_of_the_connection_gave_up_is_not_refused_as_an_error() {
    let mut parser = Parser::new();
    let not_connected = "the session's client is not connected";
    let refused = |why: &str| Presentation::Answered(Request::Acquire, Err(why.into()));
    let mut ended = Terminal::new(LIMITS);
    ended.acquire();
    ended.present(&mut parser, Presentation::Ended);
    ended.present(&mut parser, refused(not_connected));
    assert_eq!(ended.error(), None);
    ended.acquire();
    ended.present(&mut parser, refused(not_connected));
    assert_eq!(ended.error(), Some(not_connected));

    let mut revoked = Terminal::new(LIMITS);
    revoked.acquire();
    revoked.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    revoked.present(&mut parser, refused("unsupported"));
    assert_eq!(revoked.error(), Some("unsupported"));
}

/// CTL-05 and TRM-04 (pure supplement): Ready or Resize refused under a
/// restoration since superseded is not an error, and the refused desire
/// is sent again under the current authority; one refused under the
/// current authority is shown and not resent.
#[test]
fn work_refused_under_a_superseded_restoration_is_not_an_error_and_resize_is_resent() {
    let mut parser = Parser::new();
    let old = authority(2, 3);
    let desire = TerminalSize { cols: 90, rows: 34 };
    let mut terminal = restored(b"x");
    assert_eq!(terminal.resize(desire), Some(Request::Resize(old, desire)));
    let new = authority(2, 4);
    terminal.present(&mut parser, Presentation::Begin(new, geometry(10, 3)));
    assert_eq!(terminal.resize(desire), None);
    for refused in [Request::Ready(old), Request::Resize(old, desire)] {
        terminal.present(
            &mut parser,
            Presentation::Answered(refused, Err("stale".into())),
        );
    }
    assert_eq!(terminal.error(), None);
    assert_eq!(terminal.resize(desire), Some(Request::Resize(new, desire)));
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Resize(new, desire), Err("invalid".into())),
    );
    assert_eq!(terminal.error(), Some("invalid"));
    assert_eq!(terminal.resize(desire), None);
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Resize(new, desire), Err("late".into())),
    );
    assert_eq!(terminal.error(), Some("invalid"));
}

/// COM-03 queue-full and COM-04 typed cases (pure supplement): input
/// refused under the current authority is shown with how many bytes
/// were not sent, and that the input before them was accepted; input
/// refused under a superseded authority is not an error.
#[test]
fn refused_input_shows_what_was_not_sent() {
    let mut parser = Parser::new();
    let mut terminal = restored(b"x");
    terminal.present(
        &mut parser,
        Presentation::Answered(
            Request::Input(authority(2, 2), b"old".to_vec()),
            Err("stale".into()),
        ),
    );
    assert_eq!(terminal.error(), None);
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Input(authority(2, 3), b"abc".to_vec()), Ok(())),
    );
    assert_eq!(terminal.error(), None);
    terminal.present(
        &mut parser,
        Presentation::Answered(
            Request::Input(authority(2, 3), b"def".to_vec()),
            Err("full: the request does not fit".into()),
        ),
    );
    assert_eq!(
        terminal.error(),
        Some(
            "Input not sent (3 bytes; earlier input was accepted): full: the request does not fit"
        )
    );
}

/// INP-03 and COM-04 (pure supplement; owner decision on #111): a
/// refused part of a paste under the current authority shows that the
/// paste was truncated; one refused under a superseded authority is not
/// an error, and neither is an accepted one.
#[test]
fn a_refused_paste_shows_that_it_was_truncated() {
    let mut parser = Parser::new();
    let mut terminal = restored(b"x");
    let part = Paste {
        bracketed: true,
        starts: false,
        bytes: b"rest".to_vec(),
        ends: true,
    };
    for (held, answer) in [
        (authority(2, 2), Err("stale".into())),
        (authority(2, 3), Ok(())),
    ] {
        let refused = Request::Paste(held, part.clone());
        terminal.present(&mut parser, Presentation::Answered(refused, answer));
        assert_eq!(terminal.error(), None);
    }
    let refused = Request::Paste(authority(2, 3), part);
    let answer = Err("full: the request does not fit".into());
    terminal.present(&mut parser, Presentation::Answered(refused, answer));
    assert_eq!(terminal.error(), Some("Paste truncated"));
}

/// FOC-01 (pure supplement): with `focus-v1`, Focus is submitted under
/// the ready restoration's authority for each new desire once the
/// previous Focus is answered, never twice for the same one; a newly
/// ready restoration submits the current desire once. Nothing is
/// submitted before Ready is accepted, without control, once the command
/// ended, or without `focus-v1`; a refusal under the current authority
/// is shown, one under a superseded authority is not.
#[test]
fn focus_follows_each_new_desire_under_ready_authority_once() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = restored(b"x");
    terminal.present(&mut parser, Presentation::Focusable);
    assert_eq!(terminal.focus(true), None);
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Ready(held), Ok(())),
    );
    assert_eq!(terminal.focus(true), Some(Request::Focus(held, true)));
    assert_eq!(terminal.focus(true), None);
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Focus(held, true), Ok(())),
    );
    assert_eq!(terminal.focus(true), None);
    assert_eq!(terminal.focus(false), Some(Request::Focus(held, false)));
    assert_eq!(terminal.focus(false), None);
    let refused = |request, error: &str| Presentation::Answered(request, Err(error.into()));
    terminal.present(
        &mut parser,
        refused(Request::Focus(authority(2, 2), true), "stale"),
    );
    assert_eq!(terminal.error(), None);
    terminal.present(&mut parser, refused(Request::Focus(held, false), "refused"));
    assert_eq!(terminal.error(), Some("refused"));
    let newer = authority(2, 4);
    terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
    assert_eq!(terminal.focus(false), None);
    terminal.present(&mut parser, Presentation::Complete);
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Ready(newer), Ok(())),
    );
    assert_eq!(terminal.focus(false), Some(Request::Focus(newer, false)));
    assert_eq!(terminal.focus(false), None);
    terminal.present(&mut parser, Presentation::Final);
    assert_eq!(terminal.focus(true), None);
    let mut unsupported = restored(b"x");
    unsupported.present(
        &mut parser,
        Presentation::Answered(Request::Ready(held), Ok(())),
    );
    assert_eq!(unsupported.focus(true), None);
}

/// FOC-01 and STA-08 (pure supplement, #114): with `status-v1`, Set
/// viewing is submitted under the current authority on each change
/// once the previous one is answered, never twice for the same value. A
/// control period starts not viewing, so nothing is sent for false until
/// true was; a new restoration keeps the value reported, a refusal under
/// a superseded authority sends the current value again, and a refusal
/// under the current one is shown. Nothing is submitted without
/// `status-v1` (which ends with the client), without control or once the
/// command ended. An Acknowledge's refusal shows as any other.
#[test]
fn viewing_is_reported_on_each_change_within_a_control_period() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = restored(b"x");
    let ready = |held| Presentation::Answered(Request::Ready(held), Ok(()));
    terminal.present(&mut parser, ready(held));
    assert_eq!(terminal.viewing(true), None);
    terminal.present(&mut parser, Presentation::Viewable);
    assert_eq!(terminal.viewing(false), None);
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
    assert_eq!(terminal.viewing(true), None);
    let accepted = |request| Presentation::Answered(request, Ok(()));
    terminal.present(&mut parser, accepted(Request::Viewing(held, true)));
    assert_eq!(terminal.viewing(true), None);
    let newer = authority(2, 4);
    terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
    assert_eq!(terminal.viewing(true), None);
    assert_eq!(
        terminal.viewing(false),
        Some(Request::Viewing(newer, false))
    );
    assert_eq!(terminal.viewing(false), None);
    terminal.present(&mut parser, accepted(Request::Viewing(newer, false)));
    terminal.present(&mut parser, Presentation::Complete);
    terminal.present(&mut parser, ready(newer));
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(newer, true)));
    let refused = |request, error: &str| Presentation::Answered(request, Err(error.into()));
    terminal.present(&mut parser, refused(Request::Viewing(held, true), "stale"));
    assert_eq!(terminal.error(), None);
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(newer, true)));
    assert_eq!(terminal.viewing(true), None);
    terminal.present(
        &mut parser,
        refused(Request::Acknowledge(newer), "not viewing"),
    );
    assert_eq!(terminal.error(), Some("not viewing"));
    assert!(!terminal.take_unacknowledged());
    terminal.present(&mut parser, accepted(Request::Viewing(newer, true)));
    let next = authority(3, 1);
    terminal.present(&mut parser, Presentation::Granted(next, geometry(10, 3)));
    assert_eq!(terminal.viewing(false), None);
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(next, true)));
    terminal.present(&mut parser, Presentation::Final);
    assert_eq!(terminal.viewing(false), None);
    let mut ended = restored(b"x");
    ended.present(&mut parser, Presentation::Viewable);
    ended.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    assert_eq!(ended.viewing(true), None);
    ended.present(&mut parser, Presentation::Granted(next, geometry(10, 3)));
    assert_eq!(ended.viewing(true), Some(Request::Viewing(next, true)));
    ended.present(&mut parser, Presentation::Ended);
    ended.present(&mut parser, Presentation::Granted(next, geometry(10, 3)));
    assert_eq!(ended.viewing(true), None);
}

/// STA-08 (pure supplement, #114): an Acknowledge refused because a newer
/// restoration of its control period superseded it, as a resize brings,
/// is owed again, once; one refused under an earlier control period, or
/// once control ended, or accepted, is not.
#[test]
fn an_acknowledge_a_newer_restoration_superseded_is_owed_again() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = restored(b"x");
    let answered = |held, answer| Presentation::Answered(Request::Acknowledge(held), answer);
    terminal.present(&mut parser, answered(held, Ok(())));
    assert!(!terminal.take_unacknowledged());
    let newer = authority(2, 4);
    terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
    terminal.present(&mut parser, answered(held, Err("stale".into())));
    assert_eq!(terminal.error(), None);
    assert!(terminal.take_unacknowledged());
    assert!(!terminal.take_unacknowledged());
    terminal.present(&mut parser, answered(authority(1, 9), Err("stale".into())));
    assert!(!terminal.take_unacknowledged());
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    terminal.present(&mut parser, answered(newer, Err("stale".into())));
    assert!(!terminal.take_unacknowledged());
}

/// INP-04 (pure supplement; owner decision on #111): a bracketed paste
/// cut short by a target change that keeps admission owes its
/// application the end marker, once: at once while its restoration is
/// still ready; after a new restoration of the same control period,
/// under that restoration once it is ready; never once the period
/// ended, revoked, even if control comes back.
#[test]
fn a_cut_paste_owes_its_end_marker_under_the_current_authority() {
    let mut parser = Parser::new();
    let end = |held| Some(Request::Paste(held, Paste::end()));
    let held = authority(2, 3);
    let mut terminal = restored(b"x");
    let ready = |held| Presentation::Answered(Request::Ready(held), Ok(()));
    terminal.present(&mut parser, ready(held));
    assert_eq!(terminal.paste_end(), None);
    terminal.cut_paste(held);
    assert_eq!(terminal.paste_end(), end(held));
    assert_eq!(terminal.paste_end(), None);
    terminal.cut_paste(held);
    let newer = authority(2, 4);
    terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
    assert_eq!(terminal.paste_end(), None);
    terminal.present(&mut parser, Presentation::Complete);
    assert_eq!(terminal.paste_end(), None);
    terminal.present(&mut parser, ready(newer));
    assert_eq!(terminal.paste_end(), end(newer));
    assert_eq!(terminal.paste_end(), None);
    terminal.cut_paste(newer);
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    assert_eq!(terminal.paste_end(), None);
    ready_under(&mut terminal, &mut parser, authority(3, 1));
    assert_eq!(terminal.paste_end(), None);
}

/// Grants `held` with an applied restoration whose Ready was accepted.
fn ready_under(terminal: &mut Terminal, parser: &mut Parser, held: Authority) {
    terminal.present(parser, Presentation::Granted(held, geometry(10, 3)));
    terminal.present(parser, Presentation::Begin(held, geometry(10, 3)));
    terminal.present(parser, Presentation::Complete);
    terminal.present(parser, Presentation::Answered(Request::Ready(held), Ok(())));
}

/// FOC-01 and STA-08 (pure supplement; owner decision on #114, 2026-11-17):
/// while a Focus or Set viewing is unanswered, no other of its kind is
/// submitted, however often the desire changes; its answer, accepted or
/// refused, lets the latest desire go once, and nothing when that is
/// what was last submitted. Each kind waits only for its own answer.
#[test]
fn focus_and_viewing_wait_for_their_answers_and_then_send_the_latest_desire() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = restored(b"x");
    terminal.present(&mut parser, Presentation::Focusable);
    terminal.present(&mut parser, Presentation::Viewable);
    let answered = |request, answer| Presentation::Answered(request, answer);
    terminal.present(&mut parser, answered(Request::Ready(held), Ok(())));
    assert_eq!(terminal.focus(true), Some(Request::Focus(held, true)));
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
    for desired in [false, true, false, true, false] {
        assert_eq!(terminal.focus(desired), None, "focus {desired} waits");
        assert_eq!(terminal.viewing(desired), None, "viewing {desired} waits");
    }
    terminal.present(&mut parser, answered(Request::Focus(held, true), Ok(())));
    assert_eq!(
        terminal.viewing(false),
        None,
        "Focus's answer is not viewing's"
    );
    assert_eq!(terminal.focus(false), Some(Request::Focus(held, false)));
    assert_eq!(terminal.focus(true), None);
    terminal.present(&mut parser, answered(Request::Viewing(held, true), Ok(())));
    assert_eq!(
        terminal.focus(true),
        None,
        "viewing's answer is not Focus's"
    );
    assert_eq!(terminal.viewing(true), None, "true was last submitted");
    assert_eq!(terminal.viewing(false), Some(Request::Viewing(held, false)));
    let refused = Err("refused".into());
    terminal.present(&mut parser, answered(Request::Focus(held, false), refused));
    assert_eq!(terminal.error(), Some("refused"));
    assert_eq!(terminal.focus(false), None, "false was last submitted");
    assert_eq!(terminal.focus(true), Some(Request::Focus(held, true)));
}

/// STA-08 (pure supplement; owner decision on #114, 2026-11-17): an
/// Acknowledge may follow only once Set viewing true was submitted in
/// the held control period, answered or not: not while the latest
/// submitted is false or waits behind an unanswered report, nor after
/// another period's or without control. A client without `status-v1`
/// reports no viewing, so nothing holds its Acknowledge back.
#[test]
fn an_acknowledge_follows_only_viewing_true_submitted_in_the_period() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = restored(b"x");
    let answered = |request| Presentation::Answered(request, Ok(()));
    terminal.present(&mut parser, answered(Request::Ready(held)));
    assert!(terminal.viewing_reported(), "no status-v1");
    terminal.present(&mut parser, Presentation::Viewable);
    assert!(!terminal.viewing_reported(), "nothing submitted yet");
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
    assert!(terminal.viewing_reported(), "submitted, not yet answered");
    terminal.present(&mut parser, answered(Request::Viewing(held, true)));
    assert_eq!(terminal.viewing(false), Some(Request::Viewing(held, false)));
    assert!(!terminal.viewing_reported());
    assert_eq!(terminal.viewing(true), None, "waits for false's answer");
    assert!(!terminal.viewing_reported(), "true not yet submitted");
    terminal.present(&mut parser, answered(Request::Viewing(held, false)));
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
    assert!(terminal.viewing_reported());
    let newer = authority(2, 4);
    terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
    assert!(terminal.viewing_reported(), "a new restoration keeps it");
    terminal.present(
        &mut parser,
        Presentation::Granted(authority(3, 1), geometry(10, 3)),
    );
    assert!(!terminal.viewing_reported(), "another period's");
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    assert!(!terminal.viewing_reported(), "no control");
}

/// FOC-01 and STA-08 (pure supplement; owner decision on #114,
/// 2026-11-17): a revocation leaves the connection, so an unanswered
/// Focus or Set viewing is still awaited under the next grant; once the
/// client ended its answers never come, and the next client's are not
/// held back by them.
#[test]
fn only_the_end_of_the_client_forgets_unanswered_focus_and_viewing() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = restored(b"x");
    terminal.present(&mut parser, Presentation::Focusable);
    terminal.present(&mut parser, Presentation::Viewable);
    let answered = |request, answer| Presentation::Answered(request, answer);
    terminal.present(&mut parser, answered(Request::Ready(held), Ok(())));
    assert_eq!(terminal.focus(true), Some(Request::Focus(held, true)));
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    let again = authority(3, 1);
    ready_under(&mut terminal, &mut parser, again);
    assert_eq!(terminal.focus(true), None);
    assert_eq!(terminal.viewing(true), None);
    let stale = || Err("stale".into());
    terminal.present(&mut parser, answered(Request::Focus(held, true), stale()));
    terminal.present(&mut parser, answered(Request::Viewing(held, true), stale()));
    assert_eq!(terminal.error(), None);
    assert_eq!(terminal.focus(true), Some(Request::Focus(again, true)));
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(again, true)));
    terminal.present(&mut parser, Presentation::Ended);
    terminal.present(&mut parser, Presentation::Focusable);
    terminal.present(&mut parser, Presentation::Viewable);
    let later = authority(4, 1);
    ready_under(&mut terminal, &mut parser, later);
    assert_eq!(terminal.focus(true), Some(Request::Focus(later, true)));
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(later, true)));
}

/// FOC-02 (pure supplement): `focus-v1` lasts while the client does:
/// after revocation, the next grant's ready restoration is still sent
/// Focus; once the client ended, a later grant is not.
#[test]
fn focus_support_lasts_until_the_client_ends() {
    let mut parser = Parser::new();
    let mut terminal = Terminal::new(LIMITS);
    terminal.present(&mut parser, Presentation::Focusable);
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    assert_eq!(terminal.focus(true), None);
    let again = authority(3, 1);
    ready_under(&mut terminal, &mut parser, again);
    assert_eq!(terminal.focus(true), Some(Request::Focus(again, true)));
    terminal.present(&mut parser, Presentation::Ended);
    let later = authority(4, 1);
    ready_under(&mut terminal, &mut parser, later);
    assert_eq!(terminal.focus(true), None);
}

/// The top row names each control as #108 shows it.
#[test]
fn each_control_has_its_label() {
    let labels = [
        Control::Acquiring,
        Control::Restoring,
        Control::Controlling,
        Control::NotControlling,
        Control::Ended,
    ]
    .map(Control::label);
    assert_eq!(
        labels,
        [
            "Acquiring",
            "Restoring",
            "Controlling",
            "Not controlling",
            "Ended"
        ]
    );
}
