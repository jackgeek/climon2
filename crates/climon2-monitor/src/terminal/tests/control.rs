//! Control, its restorations and what the canvas shows.
use super::*;

/// CTL-05 and COM-05 (pure supplement): Ready follows only the applied
/// restoration; input additionally needs Ready accepted and a painted
/// frame, in either order, and each of the three alone is not enough.
#[test]
fn ready_applied_and_painted_stay_distinct_and_input_needs_all_three() {
    let mut parser = Parser::new();
    let mut terminal = Terminal::new(LIMITS);
    let held = authority(2, 3);
    terminal.acquire();
    assert_eq!(terminal.control(), Control::Acquiring);
    terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
    assert_eq!(terminal.control(), Control::Restoring);
    terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Display(b"hi".to_vec()));
    terminal.painted(true);
    assert_eq!(terminal.input(), None);
    assert_eq!(
        terminal.present(&mut parser, Presentation::Complete),
        Some(Request::Ready(held))
    );
    assert_eq!(terminal.input(), None, "applied alone");
    let ready = Presentation::Answered(Request::Ready(held), Ok(()));
    terminal.present(&mut parser, ready.clone());
    assert_eq!(terminal.input(), None, "applied and ready, not painted");
    terminal.painted(true);
    assert_eq!(terminal.input(), Some(held));
    assert_eq!(terminal.control(), Control::Controlling);

    let mut painted_first = restored(b"hi");
    painted_first.painted(true);
    assert_eq!(
        painted_first.input(),
        None,
        "applied and painted, not ready"
    );
    painted_first.present(&mut parser, ready);
    assert_eq!(painted_first.input(), Some(held));
}

/// CTL-05 (pure supplement): a Ready refused, or accepted for another
/// restoration, never opens input, and Complete without a beginning
/// sends no Ready.
#[test]
fn only_ready_accepted_for_the_applied_restoration_opens_input() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut refused = restored(b"x");
    refused.painted(true);
    refused.present(
        &mut parser,
        Presentation::Answered(Request::Ready(held), Err("stale".into())),
    );
    assert_eq!(refused.input(), None);
    assert_eq!(refused.error(), Some("stale"));
    let mut other = restored(b"x");
    other.painted(true);
    other.present(
        &mut parser,
        Presentation::Answered(Request::Ready(authority(2, 4)), Ok(())),
    );
    assert_eq!(other.input(), None);
    let mut granted = Terminal::new(LIMITS);
    granted.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
    assert_eq!(granted.present(&mut parser, Presentation::Complete), None);
    let mut idle = Terminal::new(LIMITS);
    idle.present(
        &mut parser,
        Presentation::Answered(Request::Ready(held), Ok(())),
    );
    assert_eq!(idle.input(), None);
}

/// TRM-04 and COM-05 (pure supplement): a staged restoration never shows
/// while it builds; the last coherent frame does, and the new one
/// replaces it whole once applied. A superseded restoration never becomes
/// current, and a new beginning closes input until its own Ready.
#[test]
fn a_restoration_replaces_the_model_whole_only_once_applied() {
    let mut parser = Parser::new();
    let mut terminal = restored(b"old\r\nrows");
    let ready = authority(2, 3);
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Ready(ready), Ok(())),
    );
    terminal.painted(true);
    let newer = authority(2, 4);
    terminal.present(&mut parser, Presentation::Begin(newer, geometry(10, 3)));
    assert_eq!(terminal.input(), None);
    terminal.present(&mut parser, Presentation::Display(b"superseded".to_vec()));
    assert_eq!(screen(&terminal).unwrap(), ["old", "rows", ""]);
    let newest = authority(2, 5);
    terminal.present(&mut parser, Presentation::Begin(newest, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Display(b"new".to_vec()));
    assert_eq!(screen(&terminal).unwrap(), ["old", "rows", ""]);
    assert_eq!(
        terminal.present(&mut parser, Presentation::Complete),
        Some(Request::Ready(newest))
    );
    assert_eq!(screen(&terminal).unwrap(), ["new", "", ""]);
}

/// Carried from #76 (owner decision, 2026-11-13): a Display at a
/// geometry the model does not have marks the model stale instead of
/// reflowing it; it keeps its frame, closes input and takes no more
/// bytes until the next restoration replaces it. At the model's own
/// geometry, live bytes apply.
#[test]
fn a_display_at_a_geometry_the_model_lacks_marks_it_stale_until_restored() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = restored(b"kept");
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Ready(held), Ok(())),
    );
    terminal.painted(true);
    terminal.present(&mut parser, Presentation::Geometry(geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Display(b"!".to_vec()));
    assert_eq!(screen(&terminal).unwrap(), ["kept!", "", ""]);
    assert_eq!(terminal.input(), Some(held));
    terminal.present(&mut parser, Presentation::Geometry(geometry(12, 3)));
    terminal.present(&mut parser, Presentation::Display(b"lost".to_vec()));
    terminal.present(&mut parser, Presentation::Geometry(geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Display(b"also".to_vec()));
    assert_eq!(screen(&terminal).unwrap(), ["kept!", "", ""]);
    assert_eq!(terminal.input(), None);
    assert_eq!(terminal.control(), Control::Restoring);
    terminal.present(&mut parser, Presentation::Complete);
    assert_eq!(screen(&terminal).unwrap(), ["kept!", "", ""]);
    let next = authority(2, 4);
    terminal.present(&mut parser, Presentation::Begin(next, geometry(12, 3)));
    terminal.present(&mut parser, Presentation::Display(b"fresh".to_vec()));
    assert_eq!(
        terminal.present(&mut parser, Presentation::Complete),
        Some(Request::Ready(next))
    );
    assert_eq!(screen(&terminal).unwrap(), ["fresh", "", ""]);
}

/// Enter "never exposing cached output": once control is revoked or the
/// connection ends, the model is a cache and is not shown, and a new
/// grant shows nothing until its own restoration is applied.
#[test]
fn a_cache_from_an_earlier_period_is_never_shown() {
    let mut parser = Parser::new();
    for end in [
        Presentation::Revoked(Revocation::Takeover),
        Presentation::Ended,
    ] {
        let mut terminal = restored(b"cached");
        assert!(terminal.view().is_some());
        terminal.present(&mut parser, end);
        assert!(terminal.view().is_none());
        assert_eq!(terminal.control(), Control::NotControlling);
        terminal.present(&mut parser, Presentation::Display(b"x".to_vec()));
        assert_eq!(terminal.present(&mut parser, Presentation::Complete), None);
        terminal.acquire();
        let again = authority(5, 6);
        terminal.present(&mut parser, Presentation::Granted(again, geometry(10, 3)));
        terminal.present(&mut parser, Presentation::Begin(again, geometry(10, 3)));
        assert!(terminal.view().is_none());
        terminal.present(&mut parser, Presentation::Display(b"live".to_vec()));
        assert_eq!(
            terminal.present(&mut parser, Presentation::Complete),
            Some(Request::Ready(again))
        );
        assert_eq!(screen(&terminal).unwrap(), ["live", "", ""]);
    }
}

/// #400: only a takeover's revocation says another client took control;
/// a session never controlled, one whose connection ended, one revoked
/// because it is ending or for an unknown reason, one granted again on
/// request, and one handed back when the client that took it left was
/// not taken over, and the command's end changes nothing.
#[test]
fn only_a_takeover_takes_control_over() {
    let mut parser = Parser::new();
    let mut terminal = Terminal::new(LIMITS);
    assert!(!terminal.taken_over());
    terminal.present(&mut parser, Presentation::Ended);
    assert!(!terminal.taken_over());
    for why in [Revocation::Ending, Revocation::Unknown] {
        let mut revoked = restored(b"held");
        revoked.present(&mut parser, Presentation::Revoked(why));
        assert_eq!(revoked.control(), Control::NotControlling, "{why:?}");
        assert!(!revoked.taken_over(), "{why:?}");
    }
    let mut terminal = restored(b"held");
    assert!(!terminal.taken_over());
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    assert!(terminal.taken_over());
    terminal.present(&mut parser, Presentation::Final);
    assert!(terminal.taken_over());
    let mut terminal = restored(b"held");
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    terminal.acquire();
    assert!(terminal.taken_over());
    let again = authority(5, 6);
    terminal.present(&mut parser, Presentation::Granted(again, geometry(10, 3)));
    assert!(!terminal.taken_over());
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    assert!(terminal.taken_over());
    // The daemon hands control back, unasked, once the client that took
    // it leaves and this monitor controlled most recently.
    let handed = authority(6, 7);
    terminal.present(&mut parser, Presentation::Granted(handed, geometry(10, 3)));
    assert!(!terminal.taken_over());
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    terminal.present(&mut parser, Presentation::Ended);
    assert!(!terminal.taken_over());
}

/// REC-02 (pure supplement, #116): a terminal keeps its last applied
/// restoration, and the output after it, as a read-only cache once its
/// control or connection ends, from one generation to the next; a
/// terminal that never applied one, staged or not, has no cache.
#[test]
fn the_last_applied_content_is_retained_read_only() {
    let mut parser = Parser::new();
    let retained = |terminal: &Terminal| {
        let view = terminal.retained()?;
        let climon2_vt::view::Screen::Normal { rows, .. } = view.screen() else {
            panic!("the normal screen");
        };
        let first = rows.iter().next()?;
        let text: String = first
            .cells()
            .filter_map(|cell| match cell.content {
                climon2_vt::view::Content::Narrow(glyph) => Some(glyph.character),
                _ => None,
            })
            .collect();
        Some(text.trim_end().to_owned())
    };
    let mut never = Terminal::new(LIMITS);
    assert_eq!(retained(&never), None);
    let held = authority(2, 3);
    never.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
    never.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
    never.present(&mut parser, Presentation::Display(b"staged".to_vec()));
    never.present(&mut parser, Presentation::Ended);
    assert_eq!(retained(&never), None);
    let mut terminal = restored(b"cache");
    terminal.present(&mut parser, Presentation::Display(b" more".to_vec()));
    terminal.present(&mut parser, Presentation::Ended);
    assert!(terminal.view().is_none());
    assert_eq!(retained(&terminal).as_deref(), Some("cache more"));
    let fresh = Authority {
        generation: 2,
        period: 1,
        restoration: 1,
    };
    terminal.present(&mut parser, Presentation::Granted(fresh, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Begin(fresh, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Display(b"next".to_vec()));
    assert_eq!(retained(&terminal).as_deref(), Some("cache more"));
    terminal.present(&mut parser, Presentation::Complete);
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    assert_eq!(retained(&terminal).as_deref(), Some("next"));
}

/// #94 and the #89 notes: a finished session's view freezes at its
/// Command final: the last output and the release that follow change
/// nothing, a staged restoration is abandoned, input closes, and the
/// frozen view still shows after revocation.
#[test]
fn the_view_freezes_at_the_command_final() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = restored(b"done");
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Ready(held), Ok(())),
    );
    terminal.painted(true);
    terminal.present(&mut parser, Presentation::Final);
    assert_eq!(terminal.input(), None);
    assert_eq!(terminal.control(), Control::Ended);
    terminal.present(
        &mut parser,
        Presentation::Display(b"\x1b[2Jreleased".to_vec()),
    );
    terminal.present(
        &mut parser,
        Presentation::Begin(authority(2, 4), geometry(10, 3)),
    );
    assert_eq!(terminal.present(&mut parser, Presentation::Complete), None);
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    terminal.present(&mut parser, Presentation::Final);
    assert_eq!(screen(&terminal).unwrap(), ["done", "", ""]);
    assert_eq!(terminal.control(), Control::Ended);

    let mut staged = restored(b"seen");
    staged.present(
        &mut parser,
        Presentation::Begin(authority(2, 4), geometry(10, 3)),
    );
    staged.present(&mut parser, Presentation::Display(b"unseen".to_vec()));
    staged.present(&mut parser, Presentation::Final);
    assert_eq!(staged.present(&mut parser, Presentation::Complete), None);
    assert_eq!(screen(&staged).unwrap(), ["seen", "", ""]);
}

/// The owner's final-view rule (2026-11-14) with terminal-integration.md
/// ("a model from an earlier control period is never shown"): a Command
/// final after revocation, or while the period's first restoration is
/// still staged, freezes no view: neither the earlier period's cache nor
/// a blank model made up for the staging is shown.
#[test]
fn a_command_final_without_a_live_model_shows_no_view() {
    let mut parser = Parser::new();
    let mut revoked = restored(b"cached");
    revoked.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    revoked.present(&mut parser, Presentation::Final);
    assert!(revoked.view().is_none());
    assert_eq!(revoked.control(), Control::Ended);

    let mut first = Terminal::new(LIMITS);
    let held = authority(2, 3);
    first.acquire();
    first.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
    first.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
    first.present(&mut parser, Presentation::Display(b"partial".to_vec()));
    first.present(&mut parser, Presentation::Final);
    assert_eq!(first.present(&mut parser, Presentation::Complete), None);
    assert!(first.view().is_none());

    let mut again = restored(b"cached");
    again.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    again.acquire();
    let next = authority(4, 5);
    again.present(&mut parser, Presentation::Granted(next, geometry(10, 3)));
    again.present(&mut parser, Presentation::Begin(next, geometry(10, 3)));
    again.present(&mut parser, Presentation::Display(b"partial".to_vec()));
    again.present(&mut parser, Presentation::Final);
    again.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    assert!(again.view().is_none());
}

/// Review of 8582801 (painted is not sticky): input needs the frame on
/// the host to show the applied restoration now. A frame that does not
/// (covered, too small, or another session selected) closes input until
/// a frame shows it again.
#[test]
fn a_frame_that_stops_showing_the_restoration_closes_input() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = restored(b"x");
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Ready(held), Ok(())),
    );
    terminal.painted(true);
    assert_eq!(terminal.input(), Some(held));
    terminal.painted(false);
    assert_eq!(terminal.input(), None);
    terminal.painted(true);
    assert_eq!(terminal.input(), Some(held));
}

/// Owner decision (2026-11-14, follow-up): the control label follows
/// control and restoration only, never visibility. Controlling once the
/// period's restoration is applied and its Ready accepted, painted or
/// not; Restoring before that, whatever the frame shows.
#[test]
fn the_control_label_ignores_whether_the_canvas_shows() {
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = restored(b"x");
    terminal.painted(true);
    assert_eq!(terminal.control(), Control::Restoring, "Ready unanswered");
    terminal.present(
        &mut parser,
        Presentation::Answered(Request::Ready(held), Ok(())),
    );
    for shown in [false, true, false] {
        terminal.painted(shown);
        assert_eq!(terminal.control(), Control::Controlling, "shown {shown}");
    }
    terminal.present(
        &mut parser,
        Presentation::Begin(authority(2, 4), geometry(10, 3)),
    );
    assert_eq!(terminal.control(), Control::Restoring);
}

/// CTL-05 (pure supplement): a finished session is sent no Resize.
#[test]
fn a_finished_session_is_sent_no_resize() {
    let mut parser = Parser::new();
    let mut terminal = restored(b"x");
    terminal.present(&mut parser, Presentation::Final);
    assert_eq!(terminal.resize(TerminalSize { cols: 80, rows: 23 }), None);
}

/// CTL-05 (pure supplement): Resize goes once per grant and desire,
/// under the held authority, and never without control.
#[test]
fn resize_follows_every_grant_and_each_new_desire_only_while_controlling() {
    let mut parser = Parser::new();
    let desire = TerminalSize { cols: 80, rows: 23 };
    let mut terminal = Terminal::new(LIMITS);
    assert_eq!(terminal.resize(desire), None);
    let first = authority(2, 3);
    terminal.present(&mut parser, Presentation::Granted(first, geometry(10, 3)));
    assert_eq!(
        terminal.resize(desire),
        Some(Request::Resize(first, desire))
    );
    assert_eq!(terminal.resize(desire), None);
    let wider = TerminalSize { cols: 81, rows: 23 };
    assert_eq!(terminal.resize(wider), Some(Request::Resize(first, wider)));
    let second = authority(4, 5);
    terminal.present(&mut parser, Presentation::Granted(second, geometry(10, 3)));
    assert_eq!(terminal.resize(wider), Some(Request::Resize(second, wider)));
    terminal.present(&mut parser, Presentation::Revoked(Revocation::Takeover));
    assert_eq!(terminal.resize(desire), None);
}
