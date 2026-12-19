//! The model's limits, its history and scrolling.
use super::*;

/// LIM-03 (pure supplement): a restoration the model's limit refuses
/// is shown as an error and sends no Ready; neither does output the
/// limit refuses.
#[test]
fn a_restoration_over_the_model_limit_is_an_error_without_ready() {
    let mut parser = Parser::new();
    let tight = Limits {
        bytes: 1,
        history_rows: 1000,
    };
    let held = authority(2, 3);
    let mut terminal = Terminal::new(tight);
    terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
    assert!(
        terminal
            .error()
            .unwrap()
            .starts_with("terminal model over its limit")
    );
    assert_eq!(terminal.present(&mut parser, Presentation::Complete), None);
    assert!(terminal.view().is_none());
    assert_eq!(
        terminal.take_rejection().as_deref(),
        terminal.error(),
        "the refused restoration drops the client"
    );
    assert_eq!(terminal.take_rejection(), None);
}

/// LIM-03 (pure supplement, rejected updates): output the model's limit
/// refuses drops the session's client once, with the error it shows, and
/// keeps the last safe content as the read-only cache once control ends;
/// nothing after the refusal reaches it. Output within the limit drops
/// nothing.
#[test]
fn refused_output_drops_the_client_once_and_keeps_the_last_safe_cache() {
    let mut parser = Parser::new();
    let mandatory = Model::mandatory(geometry(10, 3), 1000);
    // Room for the blank model and the restoration staged beside it,
    // and 40,000 bytes more; once applied, the restored model alone
    // leaves under 80,000 bytes free: one combining mark fits, 10,000
    // (16 bytes each kept, and 72 at most while each is added) do not.
    let limits = Limits {
        bytes: 2 * mandatory.current_model + 40_000,
        history_rows: 1000,
    };
    let held = authority(2, 3);
    let mut terminal = Terminal::new(limits);
    terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Display(b"safe".to_vec()));
    terminal.present(&mut parser, Presentation::Complete);
    terminal.present(&mut parser, Presentation::Display("e\u{301}".into()));
    assert_eq!(terminal.take_rejection(), None);
    assert_eq!(terminal.error(), None);
    let marks = "\u{301}".repeat(10_000);
    terminal.present(&mut parser, Presentation::Display(marks.into()));
    let why = terminal.take_rejection().expect("the client is dropped");
    assert!(why.starts_with("terminal model over its limit: "), "{why}");
    assert_eq!(terminal.error(), Some(why.as_str()));
    assert_eq!(terminal.take_rejection(), None);
    // What the dropped connection still delivers is refused, and drops
    // its session's next client no more.
    terminal.present(&mut parser, Presentation::Display(b"\r\nlater".to_vec()));
    assert_eq!(terminal.take_rejection(), None);
    terminal.present(&mut parser, Presentation::Ended);
    let cached = terminal.retained().expect("the cache is retained");
    assert_eq!(row_text(&cached, 0), "safee");
    assert_eq!(row_text(&cached, 1), "", "nothing after the refusal");
    // The next connection's refusal, here of its restoration beside the
    // full cache, drops its client again.
    let held = authority(3, 4);
    terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Complete);
    let marks = "\u{301}".repeat(10_000);
    terminal.present(
        &mut parser,
        Presentation::Display(format!("e{marks}").into()),
    );
    assert!(terminal.take_rejection().is_some());
}

/// LIM-03 (pure supplement, bounded history): a terminal's footprint is
/// its model's, and its history bytes what the model holds beyond its
/// current model; shortening gives up history a chunk at a time, oldest
/// first, never the chunk holding the newest page, and the view shows
/// the truncation. A terminal without a model holds nothing and has
/// nothing to give up.
#[test]
fn history_is_shortened_a_chunk_at_a_time_down_to_its_newest_page() {
    let mut blank = Terminal::new(LIMITS);
    assert_eq!((blank.footprint(), blank.history_bytes()), (0, 0));
    assert!(!blank.shorten());
    let lines: String = (1..=2500).map(|line| format!("{line}\r\n")).collect();
    let mut parser = Parser::new();
    let mut terminal = Terminal::new(Limits {
        bytes: 64 << 20,
        history_rows: 3000,
    });
    let held = authority(2, 3);
    terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Display(lines.into()));
    terminal.present(&mut parser, Presentation::Complete);
    let mandatory = Model::mandatory(geometry(10, 3), 3000);
    let full = terminal.history_bytes();
    assert_eq!(full, terminal.footprint() - mandatory.current_model);
    assert!(full > 2 * mandatory.recent_page, "{full}");
    assert!(terminal.shorten());
    assert!(terminal.history_bytes() < full);
    while terminal.shorten() {}
    assert!(terminal.history_bytes() >= mandatory.recent_page);
    let view = terminal.view().unwrap();
    assert_eq!(row_text(&view, 1), "2500");
}

/// TRM-05 (pure supplement): the wheel scrolls the model's history and
/// application input returns it live; a terminal with no model yet has
/// nothing to scroll.
#[test]
fn the_view_scrolls_into_history_and_input_returns_it_live() {
    let mut terminal = restored(b"a\r\nb\r\nc\r\nd\r\ne");
    let scrolled = |terminal: &Terminal| terminal.view().map(|view| view.scrolled());
    assert_eq!(scrolled(&terminal), Some(0));
    terminal.scroll(2);
    assert_eq!(scrolled(&terminal), Some(2));
    terminal.scroll(-1);
    assert_eq!(scrolled(&terminal), Some(1));
    terminal.return_live();
    assert_eq!(scrolled(&terminal), Some(0));

    let mut blank = Terminal::new(LIMITS);
    blank.scroll(1);
    blank.return_live();
    assert_eq!(blank.geometry(), None);
}

mod waiting {
    //! Tests of what waits for room in the client library (#1266): the Ready,
    //! Resize, Focus and Set viewing it refused while its operations were full.
    use super::{super::*, LIMITS, authority, geometry, restored};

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

    /// A refused save of a session's details is told to whoever asked
    /// for it, never shown as the terminal's error.
    #[test]
    fn a_refused_save_is_not_shown_as_the_terminals_error() {
        let mut terminal = controlling();
        let change = climon2_core::wire::Change::new(None, Some(None), None).unwrap();
        let refused = Err("unknown_session: gone".into());
        assert_eq!(
            hears(&mut terminal, Request::Annotate(change), refused),
            None
        );
        assert_eq!(terminal.error(), None);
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
}
