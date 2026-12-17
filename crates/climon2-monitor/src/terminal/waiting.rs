//! Tests of what waits for room in the client library (#1266): the Ready,
//! Resize, Focus and Set viewing it refused while its operations were full.
use super::{
    tests::{LIMITS, authority, geometry, restored},
    *,
};

const SMALL: TerminalSize = TerminalSize { cols: 80, rows: 23 };
const LARGE: TerminalSize = TerminalSize {
    cols: 120,
    rows: 40,
};

/// What `terminal` submits once it hears that `request` was answered.
fn hears(
    terminal: &mut Terminal,
    request: Request,
    answer: Result<(), Declined>,
) -> Option<Request> {
    let answered = Presentation::Answered(request, answer);
    terminal.present(&mut Parser::new(), answered)
}

fn full() -> Result<(), Declined> {
    Err(Declined::full("queue_full: no room".to_owned()))
}

/// Another request's answer, which frees room.
fn freed(terminal: &mut Terminal) -> Option<Request> {
    let input = Request::Input(authority(2, 3), b"x".to_vec());
    hears(terminal, input, Ok(()))
}

/// A terminal controlling under `authority(2, 3)`, its client with
/// `focus-v1` and `status-v1`.
fn controlling() -> Terminal {
    let mut terminal = restored(b"x");
    for support in [Presentation::Focusable, Presentation::Viewable] {
        terminal.present(&mut Parser::new(), support);
    }
    let ready = Request::Ready(authority(2, 3));
    assert_eq!(hears(&mut terminal, ready, Ok(())), None);
    terminal
}

/// CTL-05: a Ready refused for want of room is no error and goes again
/// once an answer frees room, once, however many more are heard; a refusal
/// for want of room frees none, and any other answer does, also a refusal
/// and a save's. Refused again, it waits again.
#[test]
fn a_ready_waits_for_room_and_goes_again_once() {
    let held = authority(2, 3);
    let ready = || Request::Ready(held);
    let mut terminal = restored(b"x");
    assert_eq!(hears(&mut terminal, ready(), full()), None);
    assert_eq!(terminal.error(), None);
    assert_eq!(terminal.control(), Control::Restoring);
    let input = Request::Input(held, b"y".to_vec());
    assert_eq!(hears(&mut terminal, input, full()), None);
    assert_eq!(freed(&mut terminal), Some(ready()));
    assert_eq!(freed(&mut terminal), None, "submitted, not yet answered");
    assert_eq!(hears(&mut terminal, ready(), full()), None);
    let change = climon2_core::wire::Change::new(None, Some(None), None).unwrap();
    let saved = hears(&mut terminal, Request::Annotate(change), Ok(()));
    assert_eq!(saved, Some(ready()));
    assert_eq!(hears(&mut terminal, ready(), full()), None);
    let stale = Request::Resize(authority(2, 2), SMALL);
    assert_eq!(
        hears(&mut terminal, stale, Err("stale".into())),
        Some(ready())
    );
    assert_eq!(hears(&mut terminal, ready(), Ok(())), None);
    assert_eq!(terminal.control(), Control::Controlling);
    assert_eq!(freed(&mut terminal), None);
}

/// CTL-05: a Ready waits only for the restoration it was for: none goes
/// once a newer one is staged, whose own Ready follows it, once control is
/// revoked or granted anew, once the command ended or once the client did.
#[test]
fn a_waiting_ready_goes_with_the_restoration_it_was_for() {
    let mut parser = Parser::new();
    let newer = authority(2, 4);
    let over = [
        Presentation::Begin(newer, geometry(10, 3)),
        Presentation::Revoked(Revocation::Takeover),
        Presentation::Granted(authority(3, 1), geometry(10, 3)),
        Presentation::Final,
        Presentation::Ended,
    ];
    for end in over {
        let mut terminal = restored(b"x");
        hears(&mut terminal, Request::Ready(authority(2, 3)), full());
        assert_eq!(terminal.present(&mut parser, end.clone()), None);
        assert_eq!(freed(&mut terminal), None, "{end:?}");
    }
    let mut terminal = restored(b"x");
    terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
    let ready = terminal.present(&mut parser, Presentation::Complete);
    assert_eq!(ready, Some(Request::Ready(newer)));
    hears(&mut terminal, Request::Ready(authority(2, 3)), full());
    assert_eq!(freed(&mut terminal), None, "the newer one is submitted");
}

/// CTL-05: a Resize refused for want of room is no error and goes again
/// once an answer frees room, as the desire is then and under the authority
/// held then; a size refused after a newer one was sent does not.
#[test]
fn a_resize_waits_for_room_and_goes_as_the_latest_size() {
    let held = authority(2, 3);
    let resize = |size| Request::Resize(held, size);
    let mut terminal = controlling();
    assert_eq!(terminal.resize(SMALL), Some(resize(SMALL)));
    hears(&mut terminal, resize(SMALL), full());
    assert_eq!(terminal.error(), None);
    assert_eq!(terminal.resize(SMALL), None);
    assert_eq!(terminal.resize(LARGE), None, "no room for a newer one");
    freed(&mut terminal);
    assert_eq!(terminal.resize(LARGE), Some(resize(LARGE)));
    assert_eq!(terminal.resize(LARGE), None);
    hears(&mut terminal, resize(SMALL), full());
    freed(&mut terminal);
    assert_eq!(terminal.resize(LARGE), None, "the newer one was sent");

    hears(&mut terminal, resize(LARGE), full());
    let newer = authority(2, 4);
    let begin = Presentation::Begin(newer, geometry(10, 3));
    terminal.present(&mut Parser::new(), begin);
    freed(&mut terminal);
    assert_eq!(terminal.resize(LARGE), Some(Request::Resize(newer, LARGE)));
    hears(&mut terminal, Request::Resize(newer, LARGE), full());
    let revoked = Presentation::Revoked(Revocation::Takeover);
    terminal.present(&mut Parser::new(), revoked);
    freed(&mut terminal);
    assert_eq!(terminal.resize(LARGE), None, "no control");
}

/// FOC-01: a Focus refused for want of room is no error and goes again once
/// an answer frees room, as the desire is then: not at all when that is
/// what the application was told before.
#[test]
fn a_focus_waits_for_room_and_goes_if_it_still_differs() {
    let focus = |focused| Request::Focus(authority(2, 3), focused);
    let mut terminal = controlling();
    assert_eq!(terminal.focus(true), Some(focus(true)));
    hears(&mut terminal, focus(true), full());
    assert_eq!(terminal.error(), None);
    assert_eq!(terminal.focus(true), None);
    freed(&mut terminal);
    assert_eq!(terminal.focus(true), Some(focus(true)));
    hears(&mut terminal, focus(true), Ok(()));
    assert_eq!(terminal.focus(false), Some(focus(false)));
    hears(&mut terminal, focus(false), full());
    freed(&mut terminal);
    assert_eq!(terminal.focus(true), None, "told before");
    assert_eq!(terminal.focus(false), Some(focus(false)));
}

/// STA-08: so does a Set viewing, and until it goes no Acknowledge may
/// follow it. One that a newer restoration superseded goes again in the
/// same way, as false too.
#[test]
fn a_set_viewing_waits_for_room_and_goes_if_it_still_differs() {
    let held = authority(2, 3);
    let mut terminal = controlling();
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
    hears(&mut terminal, Request::Viewing(held, true), full());
    assert_eq!(terminal.error(), None);
    assert!(!terminal.viewing_reported());
    assert_eq!(terminal.viewing(true), None);
    freed(&mut terminal);
    assert_eq!(terminal.viewing(false), None, "never told otherwise");
    assert_eq!(terminal.viewing(true), Some(Request::Viewing(held, true)));
    hears(&mut terminal, Request::Viewing(held, true), Ok(()));
    assert_eq!(terminal.viewing(false), Some(Request::Viewing(held, false)));
    hears(&mut terminal, Request::Viewing(held, false), full());
    freed(&mut terminal);
    assert_eq!(terminal.viewing(false), Some(Request::Viewing(held, false)));
    let newer = authority(2, 4);
    let begin = Presentation::Begin(newer, geometry(10, 3));
    terminal.present(&mut Parser::new(), begin);
    let stale = Err("stale".into());
    hears(&mut terminal, Request::Viewing(held, false), stale);
    let again = Some(Request::Viewing(newer, false));
    assert_eq!(terminal.viewing(false), again);
}

/// LIM-02: only the four wait. An Acknowledge or Acquire without room is
/// shown, and one of the four refused for another reason is too.
#[test]
fn only_a_want_of_room_for_one_of_the_four_waits() {
    let held = authority(2, 3);
    for request in [Request::Acknowledge(held), Request::Acquire] {
        let mut terminal = controlling();
        hears(&mut terminal, request, full());
        assert_eq!(terminal.error(), Some("queue_full: no room"));
    }
    let mut terminal = controlling();
    assert!(terminal.resize(SMALL).is_some());
    let refused = Err("geometry".into());
    hears(&mut terminal, Request::Resize(held, SMALL), refused);
    assert_eq!(terminal.error(), Some("geometry"));
    freed(&mut terminal);
    assert_eq!(terminal.resize(SMALL), None, "refused for good");
}

/// REC-02: the end of the client ends the wait, as its answers never come:
/// the next one's first requests go at once.
#[test]
fn the_end_of_the_client_ends_the_wait_for_room() {
    let mut parser = Parser::new();
    let mut terminal = controlling();
    assert!(terminal.resize(SMALL).is_some());
    hears(
        &mut terminal,
        Request::Resize(authority(2, 3), SMALL),
        full(),
    );
    terminal.present(&mut parser, Presentation::Ended);
    let next = authority(3, 1);
    terminal.present(&mut parser, Presentation::Granted(next, geometry(10, 3)));
    assert_eq!(terminal.resize(SMALL), Some(Request::Resize(next, SMALL)));
    let mut unselected = Terminal::new(LIMITS);
    assert_eq!(freed(&mut unselected), None);
}
