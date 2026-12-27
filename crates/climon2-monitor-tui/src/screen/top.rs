//! The permanent top row: a selected session's label, status, control, key
//! mode and hint, or why nothing is shown.
use super::*;

/// The top row's error slot: the attention jump's `notice` while it shows (owner
/// decision on #114), otherwise the session's own error, otherwise, while
/// the initial collection's late sessions still start, that discovery is
/// incomplete (owner decision, 2026-11-16).
pub(crate) fn error<'a>(
    notice: Option<&'a str>,
    own: Option<&'a str>,
    late: bool,
) -> Option<&'a str> {
    notice.or(own).or(late.then_some(LATE_INCOMPLETE))
}

/// Whether [`error`] says the session's `own` error: the `notice` wins over
/// it.
pub(super) fn failed(notice: Option<&str>, own: Option<&str>) -> bool {
    notice.is_none() && own.is_some()
}

/// The host's top row reversed, or plain during a dropped key's `flash`
/// (#1503): `text` from the left, clipped by display cell.
pub(super) fn top_row(buffer: &mut Buffer, text: &str, flash: bool) {
    let style = [Style::new().reversed(), Style::new()][usize::from(flash)];
    let blank = " ".repeat(buffer.area.width.into());
    for text in [&blank, text] {
        buffer.set_string(0, 0, text, style);
    }
}

/// The key mode's name in the status drawer (KEY-06).
pub(super) fn mode_name(mode: KeyMode) -> &'static str {
    match mode {
        KeyMode::Direct => "Direct",
        KeyMode::Prefixed => "Prefixed",
    }
}

/// A session's label with its name (#861; chrome.md, "The top border"):
/// `name • title`, or the title alone for an unnamed session.
pub(crate) fn named(
    annotations: &climon2_monitor::annotations::Annotations,
    label: &str,
) -> String {
    annotations.name.as_ref().map_or_else(
        || label.to_owned(),
        |name| format!("{} \u{2022} {label}", name.as_str()),
    )
}

/// The control slot (chrome.md, "In each monitor state"): `Read-only` over
/// retained history, `History` while a live session is scrolled back, blank
/// for a session with no content, otherwise the control held.
pub(super) fn control_slot<'a>(session: &Session<'a>) -> &'a str {
    match session.canvas {
        _ if history::read_only(session) => READ_ONLY,
        Canvas::NoContent(..) => "",
        _ => control(session),
    }
}

/// The control slot: `History` while the canvas is scrolled back into the
/// session's history, otherwise the control held.
fn control<'a>(session: &Session<'a>) -> &'a str {
    let scrolled = session
        .canvas
        .painted()
        .is_some_and(|view| view.scrolled() > 0);
    if scrolled { HISTORY } else { session.control }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{id, model};
    use super::*;
    const EMPTY: climon2_monitor::annotations::Annotations =
        climon2_monitor::annotations::Annotations {
            name: None,
            color: None,
            note: None,
        };
    use climon2_monitor::{Control, SessionState};
    use climon2_vt::Model;

    fn session<'a>(id: &'a SessionAt, control: &'a str, canvas: Canvas<'a>) -> Session<'a> {
        Session {
            id,
            label: "vim",
            annotations: &EMPTY,
            status: "Running",
            state: SessionState::Running,
            control,
            error: None,
            canvas,
        }
    }

    /// TRM-04 (pure supplement): a host too small for a session says so from
    /// the left of its top row, cut where the host ends, and that row alone
    /// is reversed, to its right edge.
    #[test]
    fn trm_04_a_host_too_small_says_so_on_its_top_row_alone() {
        let reversed = Style::new().reversed();
        for (cols, said) in [(20, "Terminal too small  "), (4, "Term")] {
            let host = Rect::new(0, 0, cols, 2);
            let mut shown = Buffer::empty(host);
            top_row(&mut shown, TOO_SMALL, false);
            let mut expected = Buffer::empty(host);
            expected.set_string(0, 0, said, reversed);
            assert_eq!(shown, expected);
        }
    }

    /// CHR-01 (pure supplement; chrome.md, "In each monitor state"): the
    /// control slot shows the control held while acquiring, restoring,
    /// controlling or on the take control screen, `History` once scrolled
    /// back, `Read-only` over a lost or final session's retained history,
    /// scrolled back or not, and is blank for a session with no content.
    #[test]
    fn chr_01_the_control_slot_says_who_controls_or_which_history_shows() {
        fn shown(control: &str, canvas: Canvas<'_>) -> String {
            control_slot(&session(&id(), control, canvas)).to_owned()
        }
        let mut model = model(4, 1, b"a\r\nb");
        for control in [Control::Acquiring, Control::Restoring, Control::Controlling] {
            assert_eq!(shown(control.label(), Canvas::Nothing), control.label());
        }
        let screen = Canvas::TakeControlScreen(TakeControlScreen::NotControlled);
        assert_eq!(shown("Not controlling", screen), "Not controlling");
        assert_eq!(
            shown("Not controlling", Canvas::NoContent("Starting", None)),
            ""
        );
        assert_eq!(
            shown("Not controlling", Canvas::Retained(model.view(), None)),
            READ_ONLY
        );
        assert_eq!(
            shown(Control::Ended.label(), Canvas::View(model.view())),
            READ_ONLY
        );
        let nothing = Canvas::NoContent("Succeeded", None);
        assert_eq!(shown(Control::Ended.label(), nothing), "");
        model.scroll(1);
        let live = Canvas::View(model.view());
        assert_eq!(shown("Controlling", live), "History");
        assert_eq!(
            shown("Not controlling", Canvas::Retained(model.view(), None)),
            READ_ONLY
        );
        assert_eq!(
            shown(Control::Ended.label(), Canvas::View(model.view())),
            READ_ONLY
        );
    }

    /// The owner's decision of 2026-11-16 on #266 (pure supplement): while
    /// the initial collection's late sessions still start, the top row's
    /// error slot says discovery is incomplete with a row selected too,
    /// unless the session has its own error, which it never hides.
    /// The attention jump's notice shows there first while it shows (NOT-03, owner
    /// decision on #114).
    #[test]
    fn a_late_collection_shows_in_the_error_slot_unless_the_session_has_its_own() {
        let late = "Discovery incomplete: some sessions are still starting";
        assert_eq!(error(None, None, false), None);
        assert_eq!(error(None, None, true), Some(late));
        assert_eq!(error(None, Some("timed out"), true), Some("timed out"));
        assert_eq!(error(None, Some("timed out"), false), Some("timed out"));
        let notice = "No sessions need attention";
        assert_eq!(error(Some(notice), Some("timed out"), true), Some(notice));
        assert_eq!(error(Some(notice), None, false), Some(notice));
    }

    /// TRM-05 (pure supplement; owner decision on #112): while the canvas is
    /// scrolled back into history the control slot says `History`; live, it
    /// says the control held.
    #[test]
    fn while_scrolled_back_the_control_slot_says_history() {
        let mut model = model(4, 1, b"a\r\nb");
        let id = id();
        let slot = |model: &Model| {
            let view = model.view();
            let session = Session {
                id: &id,
                label: "",
                annotations: &EMPTY,
                status: "",
                state: SessionState::Idle,
                control: "Controlling",
                error: None,
                canvas: Canvas::View(view),
            };
            control(&session).to_owned()
        };
        assert_eq!(slot(&model), "Controlling");
        model.scroll(1);
        assert_eq!(slot(&model), "History");
    }

    /// CHR-02 (pure supplement, #2054): only the session's own error, with
    /// no notice over it, is an error; that discovery is incomplete is not.
    #[test]
    fn chr_02_only_the_sessions_own_error_is_one() {
        let (notice, own) = (Some("copied"), Some("timed out"));
        assert!(failed(None, own));
        for (notice, own) in [(None, None), (notice, None), (notice, own)] {
            assert!(!failed(notice, own), "{notice:?} {own:?}");
        }
    }
}
